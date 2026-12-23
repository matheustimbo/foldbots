// The contract's recorded sequences, and what they record of a client's state. For tests.
import { encodeBotActivity, encodeDevice, encodeFailureReason, encodeMessageState, encodeRequestKind, type ChannelId, type RequestSummary } from "@foldbots/client-contract";
import type { ClientState } from "../src/core/model.ts";

export interface Sequence {
  readonly steps: readonly { readonly step: string; readonly envelope?: unknown; readonly ms?: number }[];
  readonly expected: { readonly commands: Record<string, string>; readonly liveness: unknown; readonly devices: unknown; readonly links: unknown } & Record<string, unknown>;
}
export const sequences = import.meta.glob<Sequence>("../../../crates/client-contract/sequences/*.json", { eager: true, import: "default" });

const asked = ({ requestId, kind, place }: RequestSummary) => ({ requestId, kind: kind === undefined ? null : encodeRequestKind(kind), place: place ?? null });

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
          page: state.histories.get(c.channelId)?.messages.map((m) => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state), failure: m.failure === undefined ? null : encodeFailureReason(m.failure) })) ?? null,
          ended: endedOf(state, c.channelId),
        },
      ]),
    ),
    requests: state.requests.map((r) => ({ ...asked(r), detail: state.details.get(r.requestId)?.request.detail.kind ?? null })),
    spaceFull: state.spaceFull,
    away: state.away && { since: state.away.since, dismissed: state.away.dismissed },
    devices: state.devices?.map(encodeDevice) ?? null,
  };
}

/** Notes in `links` how the link the client holds stands. It holds one at a time, and a sequence records every one it made. */
export function noteLink(links: Record<string, string>, { link }: ClientState): void {
  if (link?.step === "open") links[link.linkId] = "open";
  if (link?.step !== "ended") return;
  const { ending } = link;
  // That it was this screen that cancelled it is the client's own to know.
  links[link.linkId] = ending.how === "used" ? `used ${ending.clientId}` : ending.how === "cancelledHere" ? "cancelled" : ending.how;
}

function endedOf(state: ClientState, channelId: ChannelId) {
  const page = state.endedPages.get(channelId);
  if (page === undefined || page.stale) return null;
  return page.requests.map(({ request, resolution }) => ({ ...asked(request), resolution: resolution.by === "$unknown" ? String(resolution.raw.by) : resolution.by }));
}
