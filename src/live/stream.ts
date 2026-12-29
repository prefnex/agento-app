import { apiHeaders, apiUrl, request } from "@/gateway/api";
import { session } from "@/gateway/session";

export interface LiveEvent {
  type: string;
}

type Listener = (event: LiveEvent) => void;

/** The server sends a line every 30 seconds: longer silence is a dead stream. */
const SILENCE_MS = 45_000;
const FIRST_RETRY_MS = 1000;
const LONGEST_RETRY_MS = 30_000;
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
    try {
      await this.read(connection);
    } catch {
      // Handled like a stream that ended.
    }
    if (this.connection === connection) {
      connection.abort();
      this.connection = null;
      clearTimeout(this.watchdog);
      this.onStatus(false);
      this.scheduleRetry();
    }
  }

  private async read(connection: AbortController): Promise<void> {
    const uid = crypto.randomUUID();
    this.watch(connection);
    const response = await fetch(apiUrl(`/live?uid=${uid}`), {
      credentials: "omit",
      headers: { ...apiHeaders(), Accept: "text/event-stream" },
      signal: connection.signal,
    });
    if (!(response.ok && response.body)) {
      throw new Error(`The live stream answered ${response.status}`);
    }

    const reader = response.body
      .pipeThrough(new TextDecoderStream())
      .getReader();
    let isSubscribed = false;
    let pending = "";
    for (;;) {
      const { done, value } = await reader.read();
      if (done) {
        return;
      }
      this.watch(connection);
      if (!isSubscribed) {
        // The server knows the stream once its first bytes are here.
        isSubscribed = true;
        this.subscribe(uid, connection);
      }
      pending += value;
      const frames = pending.split("\n\n");
      pending = frames.pop() ?? "";
      for (const frame of frames) {
        this.deliver(frame);
      }
    }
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
