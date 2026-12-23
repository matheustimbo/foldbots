// The text in a conversation's field, and where it goes: to everyone as a message, or to one request as
// its answer. It is settled when the owner goes to the field, or by them, and nothing that arrives or leaves changes it.
import type { BotRequestId, ChannelId } from "@foldbots/client-contract";
import { useContext, useState } from "react";
import { MemoryContext } from "./memory.ts";

/** A request, as it was when the owner's text was pointed at it: what it asked is still said once it is gone. */
export interface AnswerTo {
  readonly requestId: BotRequestId;
  /** The question, and the bot that asks it, ready to show. */
  readonly question: string;
  readonly bot: string;
}

export type Destination = "message" | AnswerTo;

export interface Draft {
  readonly text: string;
  /** Null: nothing was written or chosen yet. */
  readonly to: Destination | null;
}

/**
 * `offered` is where a text that starts now goes, when nothing else was chosen. `answered` tells a request
 * the owner answered some other way: with nothing written, it holds the field no more.
 */
export function useDraft(channelId: ChannelId, offered: Destination, answered: (requestId: BotRequestId) => boolean) {
  // What was not sent yet waits here for the owner to come back to this conversation.
  const { drafts } = useContext(MemoryContext);
  const [draft, setDraft] = useState<Draft>(() => drafts.get(channelId) ?? { text: "", to: null });
  /** Where it went when the owner came to the empty field: they saw that, and what they write goes there. */
  const [seen, setSeen] = useState<Destination | null>(null);
  const kept = draft.to ?? seen ?? offered;
  // The one place that says where the text goes: what the screen shows is what a new text is kept with.
  const to = kept !== "message" && draft.text === "" && answered(kept.requestId) ? "message" : kept;
  const set = (next: Draft, keep: boolean) => {
    setDraft(next);
    if (keep) drafts.set(channelId, next);
    else drafts.delete(channelId);
  };
  return {
    text: draft.text,
    to,
    /** The owner chose it, wrote something, or is in the field. */
    settled: draft.to !== null || seen !== null,
    /** The owner is in the field. */
    enter: () => setSeen(to),
    /** They left it. With nothing written, it goes again where it is offered. */
    leave: () => setSeen(null),
    write: (text: string) => set({ text, to }, text !== "" || to !== "message"),
    point: (next: Destination) => set({ text: draft.text, to: next }, true),
    /** It went. What the owner writes next is a message: an answer is one text. */
    sent: () => set({ text: "", to: "message" }, false),
  };
}
