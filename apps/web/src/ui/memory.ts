// What the page remembers while it is open, and the service does not keep: the text not sent yet in
// each conversation, what is filled in a letter, and the owner's answers as they gave them.
import { isBlank, type BotRequestId, type ChannelId, type Timestamp } from "@foldbots/client-contract";
import { createContext } from "react";
import type { ClientState } from "../core/model.ts";
import type { Draft } from "./draft.ts";
import type { Filled } from "./Letter.tsx";
import { isEmpty } from "./Questions.tsx";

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

/** Whether a page that is loaded again loses anything of the owner's: a text, or an answer half filled in, that was not sent. */
export const hasUnsent = ({ drafts, filled }: Memory, { requests, outgoing }: ClientState): boolean =>
  [...drafts.values()].some(({ text }) => !isBlank(text)) ||
  outgoing.some(({ status }) => status !== "accepted") ||
  requests.some(({ requestId }) => {
    const letter = filled.get(requestId);
    return letter !== undefined && (!isBlank(letter.note) || letter.drafts.some((draft) => !isEmpty(draft)));
  });

export const MemoryContext = createContext<Memory>(newMemory());
