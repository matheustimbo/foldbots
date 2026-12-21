// The contract's recorded sequences, and what they record of a client's state. For tests.
import { encodeBotActivity, encodeMessageState } from "@foldbots/client-contract";
import type { ClientState } from "../src/core/model.ts";

export interface Sequence {
  readonly steps: readonly { readonly step: string; readonly envelope?: unknown }[];
  readonly expected: { readonly commands: Record<string, string> } & Record<string, unknown>;
}
export const sequences = import.meta.glob<Sequence>("../../../crates/client-contract/sequences/*.json", { eager: true, import: "default" });

/** What a sequence records of a client's state. */
export function recorded(state: ClientState) {
  return {
    clientId: state.clientId,
    position: state.position === null ? "" : String(state.position),
    stale: [...(state.owed.state ? ["state"] : []), ...[...state.owed.pages].map((id) => `page ${id}`)].sort(),
    bots: Object.fromEntries(state.bots.map((b) => [b.botId, encodeBotActivity(b.activity)])),
    channels: Object.fromEntries(
      state.channels.map((c) => [
        c.channelId,
        {
          unread: c.unread,
          readUpTo: c.readUpTo,
          lastMessageId: c.lastMessage?.messageId ?? null,
          page: state.histories.get(c.channelId)?.messages.map((m) => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state) })) ?? null,
        },
      ]),
    ),
    requests: state.requests.map((r) => ({ requestId: r.requestId, detail: state.details.get(r.requestId)?.request.detail.kind ?? null })),
    away: state.away && { since: state.away.since, dismissed: state.away.dismissed },
  };
}
