// What a client keeps in the browser under one name, which every tab of the browser reads and writes.

export interface Store {
  readonly read: () => string | null;
  readonly write: (text: string | null) => void;
}

/**
 * A text that the tabs share. This one erases only what it wrote itself or loaded with, and never writes over what
 * another asked the service for and has no answer to. Of two texts with no request, the last one written stays.
 */
export class Kept {
  readonly #store: Store | undefined;
  /** Whether a text holds a request that has no answer yet. */
  readonly #asks: (text: string) => boolean;
  /** What this tab wrote last, or loaded with. */
  #own: string | null = null;

  constructor(store: Store | undefined, asks: (text: string) => boolean) {
    this.#store = store;
    this.#asks = asks;
  }

  /** What is kept, for this tab to go on from. What another version of the app kept, which `canRead` says, is not this tab's to erase. */
  takeUp(canRead: (text: string) => boolean): string | null {
    const now = this.read();
    return (this.#own = now !== null && canRead(now) ? now : null);
  }

  read(): string | null {
    return this.#store?.read() ?? null;
  }

  /** What is kept is this tab's own. */
  get isOwn(): boolean {
    const now = this.read();
    return now !== null && now === this.#own;
  }

  /** Null: this tab has nothing to keep any more. */
  write(text: string | null): void {
    if (text === this.#own) return; // nothing new, and another tab may have written since
    const now = this.read();
    if (now !== null && now !== this.#own && (text === null || this.#asks(now))) return;
    this.#replace(text);
  }

  /** Whoever wrote what is kept: for a browser that the service refused, which is every tab of it. */
  force(text: string | null): void {
    if (this.read() !== text) this.#replace(text);
  }

  #replace(text: string | null): void {
    this.#store?.write(text);
    if (this.read() === text) this.#own = text; // a browser that is full keeps what it had
  }
}
