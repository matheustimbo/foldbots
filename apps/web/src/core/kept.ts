// What a client keeps in the browser under one name, which every tab of the browser reads and writes.

import { ClientId } from "@foldbots/client-contract";

/** What was asked for and has no answer yet: the same text goes again, under the same id. */
export interface Asked {
  readonly text: string;
  /** What the service it was asked of calls this browser: another one, at the same address, calls it something else. An older version of the app did not keep it. */
  readonly clientId?: ClientId;
}

export function readAsked(value: unknown): Asked | null {
  const { text, clientId } = (value ?? {}) as { text?: unknown; clientId?: unknown };
  return typeof text === "string" ? { text, ...(typeof clientId === "string" ? { clientId: ClientId(clientId) } : {}) } : null;
}

export interface Store {
  readonly read: () => string | null;
  readonly write: (text: string | null) => void;
}

/**
 * A text that the tabs share. This one erases only what it wrote itself or loaded with, and never writes over what
 * another asked the service for and has no answer to. Of two texts with no request, the last one that the owner typed stays.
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

  /**
   * Null: this tab has nothing to keep any more. `byOwner`: the owner typed or pressed here. What a service said, or that
   * it is another one, is no reason to write over what the owner did since in another tab.
   */
  write(text: string | null, byOwner: boolean): void {
    if (text === this.#own) return; // nothing new, and another tab may have written since
    const now = this.read();
    if (now !== null && now !== this.#own && (text === null || !byOwner || this.#asks(now))) return;
    this.#store?.write(text);
    if (this.read() === text) this.#own = text; // a browser that is full keeps what it had
  }

  /** Writes over what is kept, whoever wrote it, and goes on from there as from its own. Returns whether the browser kept it. */
  take(text: string | null): boolean {
    this.#store?.write(text);
    if (this.read() !== text) return false;
    this.#own = text;
    return true;
  }

  /** Whoever wrote what is kept, whose it stays: for a browser that the service refused, which is every tab of it. */
  force(text: string | null): void {
    const now = this.read();
    if (now === text) return;
    this.#store?.write(text);
    if (now === this.#own && this.read() === text) this.#own = text;
  }
}
