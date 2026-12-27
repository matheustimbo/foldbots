// What the page remembers while it is open, and the service does not keep: the text not sent yet in
// each conversation and in the fields of a form, what is filled in a letter, the owner's answers as they gave them, and where the bots made here work.
import { isBlank, type BotId, type BotRequestId, type ChannelId, type FolderPath, type Timestamp } from "@foldbots/client-contract";
import { createContext, useContext, useEffect } from "react";
import type { FoldClient } from "../core/client.ts";
import { isRenamed } from "../core/channels.ts";
import { changesOf } from "../core/edit-bot.ts";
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
  /** What the owner typed in a form that keeps it for itself alone, by field, while that form is on screen. */
  readonly typed: Map<string, string | null>;
  readonly given: Map<BotRequestId, Given>;
  /** The folder that each bot made in this page got: a bot in the state does not say its own. */
  readonly arrived: Map<BotId, FolderPath>;
}

export const newMemory = (): Memory => ({ drafts: new Map(), filled: new Map(), typed: new Map(), given: new Map(), arrived: new Map() });

/**
 * Whether a page that is loaded again, or shut out, loses anything of the owner's that was not sent: a text in any field,
 * an answer half filled in, a bot being made that the browser could not keep, or what is changed of a channel or of a bot. The one
 * place that says so: a field whose text is in none of these tells of it by `useTyped`.
 */
export function hasUnsent({ drafts, filled, typed }: Memory, client: FoldClient): boolean {
  const state = client.getState();
  return (
    [...drafts.values()].some(({ text }) => !isBlank(text)) ||
    [...typed.values()].some((text) => text === null || !isBlank(text)) ||
    hasUnsentText(state) ||
    client.losesDraft() ||
    state.requests.some(({ requestId }) => {
      const letter = filled.get(requestId);
      return letter !== undefined && (!isBlank(letter.note) || letter.drafts.some((draft) => !isEmpty(draft)));
    })
  );
}

/** All of what the owner wrote or chose and did not send, to copy before the page goes. Each text is a paragraph. */
export function unsentText({ drafts, filled, typed }: Memory, state: ClientState): string {
  const { outgoing, answers, requests, draft, channelDraft, edit } = state;
  const edited = edit === null ? {} : changesOf(state, edit);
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
    ...(channelDraft !== null && isRenamed(channelDraft) ? [channelDraft.name] : []),
    edited.name ?? "",
    edited.job ?? "",
    ...[...typed.values()].filter((text) => text !== null),
  ]
    .map((text) => text.trim())
    .filter((text) => text !== "")
    .join("\n\n");
}

export const MemoryContext = createContext<Memory>(newMemory());

/** Tells of what the owner typed in a field that nothing else keeps. Null marks a non-text choice, empty means used or given up. */
export function useTyped(field: string, text: string | null): void {
  const { typed } = useContext(MemoryContext);
  useEffect(() => {
    typed.set(field, text);
    return () => void typed.delete(field);
  }, [typed, field, text]);
}
