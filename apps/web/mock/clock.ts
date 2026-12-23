/** A clock moved by hand, for tests. Between timers it lets every promise and microtask run. */
export class Clock {
  #now = 0;
  #timers: { readonly at: number; readonly run: () => void }[] = [];
  /** Every wait asked for, in ms, in order. */
  readonly waits: number[] = [];

  /** The time, in ms since it was made. */
  readonly now = (): number => this.#now;

  readonly setTimer = (run: () => void, ms: number): (() => void) => {
    const timer = { at: this.#now + ms, run };
    this.#timers.push(timer);
    this.waits.push(ms);
    return () => {
      this.#timers = this.#timers.filter((t) => t !== timer);
    };
  };

  /** Lets what is ready run, without moving the time. */
  readonly settle = (): Promise<void> => new Promise((resolve) => setTimeout(resolve));

  async advance(ms: number): Promise<void> {
    const end = this.#now + ms;
    await this.settle();
    for (;;) {
      const next = this.#timers.filter((t) => t.at <= end).sort((a, b) => a.at - b.at)[0];
      if (next === undefined) break;
      this.#timers = this.#timers.filter((t) => t !== next);
      this.#now = next.at;
      next.run();
      await this.settle();
    }
    this.#now = end;
  }

  get pending(): number {
    return this.#timers.length;
  }
}
