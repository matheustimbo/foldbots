// What the page remembers while it is open, and the service does not keep: the text not sent yet in
// each conversation, what is filled in a letter, and the owner's answers as they gave them.
import type { BotRequestId, ChannelId, Timestamp } from "@foldbots/client-contract";
import { createContext } from "react";
import type { Draft } from "./draft.ts";
import type { Filled } from "./Letter.tsx";

export interface Given {
  /** The question as the letter had it. */
  readonly question: string;
  /** The answer in words, or null when it has none. */
  readonly words: string | null;
  readonly at: Timestamp;
}

export interface Memory {
  readonly drafts: Map<ChannelId, Draft>;
  readonly filled: Map<BotRequestId, Filled>;
  readonly given: Map<BotRequestId, Given>;
}

export const newMemory = (): Memory => ({ drafts: new Map(), filled: new Map(), given: new Map() });

export const MemoryContext = createContext<Memory>(newMemory());
