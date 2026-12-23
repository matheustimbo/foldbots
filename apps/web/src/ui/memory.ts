// What the page remembers while it is open, and the service does not keep: the text not sent yet in
// each conversation, what is filled in a letter, the owner's answers as they gave them, and where the bots made here work.
import { isBlank, type BotId, type BotRequestId, type ChannelId, type FolderPath, type Timestamp } from "@foldbots/client-contract";
import { createContext } from "react";
import { hasUnsentText, type ClientState } from "../core/model.ts";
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
  /** The folder that each bot made in this page got: a bot in the state does not say its own. */
  readonly arrived: Map<BotId, FolderPath>;
}

export const newMemory = (): Memory => ({ drafts: new Map(), filled: new Map(), given: new Map(), arrived: new Map() });

/** Whether a page that is loaded again, or shut out, loses anything of the owner's: a text, or an answer half filled in, that was not sent. */
export const hasUnsent = ({ drafts, filled }: Memory, state: ClientState): boolean =>
  [...drafts.values()].some(({ text }) => !isBlank(text)) ||
  hasUnsentText(state) ||
  state.requests.some(({ requestId }) => {
    const letter = filled.get(requestId);
    return letter !== undefined && (!isBlank(letter.note) || letter.drafts.some((draft) => !isEmpty(draft)));
  });

/** All of what the owner wrote or chose and did not send, to copy before the page goes. Each text is a paragraph. */
export function unsentText({ drafts, filled }: Memory, state: ClientState): string {
  const { outgoing, answers, requests, draft } = state;
  const chosen = ({ chosen: labels, ownWords }: { readonly chosen: readonly string[]; readonly ownWords?: string }) => [...labels, ownWords ?? ""].join("\n");
  return [
    ...[...drafts.values()].map(({ text }) => text),
    ...outgoing.flatMap(({ status, text }) => (status === "accepted" ? [] : [text])),
    ...[...answers.values()].flatMap(({ status, reply }) => {
      if (status === "accepted") return [];
      return reply.answer === "reply" ? reply.replies.map(chosen) : reply.answer === "denyWithNote" ? [reply.note] : [];
    }),
    ...requests.flatMap(({ requestId }) => {
      const letter = filled.get(requestId);
      return letter === undefined ? [] : [letter.note, ...letter.drafts.map(chosen)];
    }),
    ...(draft?.touched === true ? [draft.name, draft.job] : []),
  ]
    .map((text) => text.trim())
    .filter((text) => text !== "")
    .join("\n\n");
}

export const MemoryContext = createContext<Memory>(newMemory());
