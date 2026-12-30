import { apiHeaders, apiUrl, request } from "@/gateway/api";
import { session } from "@/gateway/session";

export interface LiveEvent {
  area?: string;
  commandId?: string;
  conversationId?: string;
  type: string;
}

type Listener = (event: LiveEvent) => void;

/** The server sends a line every 30 seconds: longer silence is a dead stream. */
const SILENCE_MS = 45_000;
const FIRST_RETRY_MS = 1000;
const LONGEST_RETRY_MS = 30_000;
/** Characters. The request keeps all it received, so a long one starts over. */
const LONGEST_STREAM = 2_000_000;
const DATA_LINE = /^data: ?(.*)$/m;

/**
 * The one live connection of the app (T109 API-30..34). It opens when the
 * first screen listens, survives moving between screens, and comes back by
 * itself. `onReconnect` runs after a gap, because missed events are not
 * repeated.
 */
class LiveStream {
  onReconnect: () => void = () => undefined;
  onStatus: (isConnected: boolean) => void = () => undefined;

  private channel: string | null = null;
  private connection: AbortController | null = null;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private watchdog: ReturnType<typeof setTimeout> | undefined;
  private failures = 0;
  private wasConnected = false;
  private readonly listeners = new Set<Listener>();

  listen(listener: Listener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  open(channel: string): void {
    if (this.channel === channel) {
      return;
    }
    this.close();
    this.channel = channel;
    this.connect();
  }

  close(): void {
    this.channel = null;
    this.wasConnected = false;
    this.failures = 0;
    clearTimeout(this.retryTimer);
    clearTimeout(this.watchdog);
    this.connection?.abort();
    this.connection = null;
  }

  /** The network is back, or the device woke up: don't wait for the timer. */
  retryNow(): void {
    if (this.channel && !this.connection) {
      clearTimeout(this.retryTimer);
      this.connect();
    }
  }

  private async connect(): Promise<void> {
    const connection = new AbortController();
    this.connection = connection;
    await this.read(connection);
    if (this.connection === connection) {
      connection.abort();
      this.connection = null;
      clearTimeout(this.watchdog);
      this.onStatus(false);
      this.scheduleRetry();
    }
  }

  /**
   * XMLHttpRequest, not `fetch`: in WebKitGTK a streamed `fetch` holds back
   * an event that arrived together with the one before it, until more data
   * comes. EventSource can't send the token.
   */
  private read(connection: AbortController): Promise<void> {
    return new Promise((resolve) => {
      const uid = crypto.randomUUID();
      const xhr = new XMLHttpRequest();
      let isSubscribed = false;
      let seen = 0;

      xhr.onprogress = () => {
        if (xhr.status !== 200 || connection.signal.aborted) {
          return;
        }
        this.watch(connection);
        if (!isSubscribed) {
          // The server knows the stream once its first bytes are here.
          isSubscribed = true;
          this.subscribe(uid, connection);
        }
        const text = xhr.responseText;
        let end = text.indexOf("\n\n", seen);
        while (end !== -1) {
          const frame = text.slice(seen, end);
          seen = end + 2;
          this.deliver(frame);
          end = text.indexOf("\n\n", seen);
        }
        if (seen > LONGEST_STREAM) {
          connection.abort();
        }
      };
      xhr.onloadend = () => resolve();
      connection.signal.addEventListener("abort", () => xhr.abort());

      xhr.open("GET", apiUrl(`/live?uid=${uid}`));
      const headers = { ...apiHeaders(), Accept: "text/event-stream" };
      for (const [name, value] of Object.entries(headers)) {
        xhr.setRequestHeader(name, value);
      }
      this.watch(connection);
      xhr.send();
    });
  }

  private async subscribe(
    uid: string,
    connection: AbortController
  ): Promise<void> {
    try {
      await request("POST", "/live/subscribe", {
        body: { uid, channel: this.channel },
      });
    } catch {
      connection.abort();
      return;
    }
    const isBack = this.wasConnected || this.failures > 0;
    this.wasConnected = true;
    this.failures = 0;
    this.onStatus(true);
    if (isBack) {
      this.onReconnect();
    }
  }

  private deliver(frame: string): void {
    const data = DATA_LINE.exec(frame)?.[1];
    if (!data) {
      return;
    }
    const { payload } = JSON.parse(data) as { payload?: LiveEvent };
    if (payload?.type) {
      for (const listener of this.listeners) {
        listener(payload);
      }
    }
  }

  private watch(connection: AbortController): void {
    clearTimeout(this.watchdog);
    this.watchdog = setTimeout(() => connection.abort(), SILENCE_MS);
  }

  private scheduleRetry(): void {
    if (!(this.channel && session.token)) {
      return;
    }
    const longest = Math.min(
      FIRST_RETRY_MS * 2 ** this.failures,
      LONGEST_RETRY_MS
    );
    this.failures += 1;
    this.retryTimer = setTimeout(
      () => this.connect(),
      longest / 2 + (Math.random() * longest) / 2
    );
  }
}

export const liveStream = new LiveStream();
