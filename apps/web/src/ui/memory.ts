// What the page remembers while it is open, and the service does not keep: the text not sent yet in
// each conversation, and the owner's answers as they gave them.
import type { BotRequestId, ChannelId, Timestamp } from "@foldbots/client-contract";
import { createContext } from "react";

export interface Given {
  /** The question as the letter had it. */
  readonly question: string;
  /** The answer in words, or null when it has none. */
  readonly words: string | null;
  readonly at: Timestamp;
}

export interface Memory {
  readonly drafts: Map<ChannelId, string>;
  readonly given: Map<BotRequestId, Given>;
}

export const newMemory = (): Memory => ({ drafts: new Map(), given: new Map() });

export const MemoryContext = createContext<Memory>(newMemory());
