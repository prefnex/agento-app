import { type LiveEvent, liveStream } from "@/live/stream";

/**
 * Stands in for `@adonisjs/transmit-client`, which signs in with a cookie.
 * Each screen of the site opens and closes one of these; here they all
 * listen to the app's one connection, which outlives them.
 */
class Subscription {
  private readonly channel: string;
  private readonly stops = new Set<() => void>();

  constructor(channel: string) {
    this.channel = channel;
  }

  onMessage(handler: (event: LiveEvent) => void): () => void {
    const stop = liveStream.listen(handler);
    this.stops.add(stop);
    return stop;
  }

  async create(): Promise<void> {
    await Promise.resolve(liveStream.open(this.channel));
  }

  async delete(): Promise<void> {
    for (const stop of this.stops) {
      await Promise.resolve(stop());
    }
  }
}

export class Transmit {
  subscription(channel: string): Subscription {
    return new Subscription(channel);
  }

  close(): void {
    // The connection belongs to the app, not to one screen.
  }
}
