// The contract's recorded sequences, and what they record of a client's state. For tests.
import { encodeBotActivity, encodeDevice, encodeFailureReason, encodeMessageState, encodeNeedsComputer, encodeRequestKind, encodeUpdatePhase, encodeUpdateProblem, encodeUpdateResult, type ChannelId, type ClientId, type RequestSummary, type UpdateDevice, type UpdateRun } from "@foldbots/client-contract";
import type { ClientState } from "../src/core/model.ts";
import { folderNotices } from "../src/core/notices.ts";
import { hasNewPage, shownNotice } from "../src/core/update.ts";

export interface Sequence {
  readonly steps: readonly { readonly step: string; readonly envelope?: unknown; readonly ms?: number; readonly state?: Record<string, unknown> }[];
  readonly expected: { readonly commands: Record<string, string>; readonly liveness: unknown; readonly devices: unknown; readonly links: unknown; readonly removedBots: unknown; readonly notices: unknown; readonly made: unknown; readonly update: unknown } & Record<string, unknown>;
}
const all = import.meta.glob<Sequence>("../../../crates/client-contract/sequences/*.json", { eager: true, import: "default" });

const nameOf = (path: string) => path.split("/").at(-1) ?? "";
export const recordedNames = Object.keys(all).map(nameOf).sort();
export const sequences = all;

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
          page: pageOf(state, c.channelId),
          ended: endedOf(state, c.channelId),
        },
      ]),
    ),
    requests: state.requests.map((r) => ({ ...asked(r), detail: state.details.get(r.requestId)?.request.detail.kind ?? null })),
    spaceFull: state.spaceFull,
    away: state.away && { since: state.away.since, dismissed: state.away.dismissed },
    devices: state.devices?.map(encodeDevice) ?? null,
    removedBots: state.removedBots?.map((b) => ({ botId: b.botId, channelId: b.channelId, notice: b.folderNotice?.folderName ?? null, page: pageOf(state, b.channelId) })) ?? null,
    notices: Object.fromEntries(
      folderNotices(state).map(({ bot, notice, behind }) => [bot.botId, { noticeId: notice.noticeId, folder: notice.folderName, waiting: notice.waiting, behind: behind?.map((n) => n.folderName) ?? null }]),
    ),
    update: updateOf(state),
  };
}

const deviceOf = (by: UpdateDevice | undefined, me: ClientId | null) => (by === undefined ? null : { name: by.deviceName, own: by.clientId === me });

function updateOf({ update, clientId }: ClientState) {
  const { now } = update;
  if (now === null) return null;
  const { running, phase, since, run, look, offer, last, left } = now;
  const runOf = ({ runId, by, at }: UpdateRun) => ({ runId, by: deviceOf(by, clientId), at });
  const shown = shownNotice(update, clientId);
  return {
    version: running.versionId,
    newPage: hasNewPage(update),
    phase: encodeUpdatePhase(phase),
    since,
    run: run === undefined ? null : runOf(run),
    look: look === undefined ? null : look.failed ? "failed" : "answered",
    offer: offer === undefined ? null : { offerId: offer.offerId, needsComputer: offer.needsComputer === undefined ? null : encodeNeedsComputer(offer.needsComputer) },
    last: last === undefined ? null : { run: runOf(last.run), ended: [encodeUpdateResult(last.result), ...(last.problem === undefined ? [] : [encodeUpdateProblem(last.problem)])].join(" ") },
    left: left === undefined ? null : { run: runOf(left.run), by: deviceOf(left.by, clientId) },
    notice: shown && { noticeId: shown.noticeId, device: shown.deviceName, waiting: shown.waiting },
  };
}

const pageOf = (state: ClientState, channelId: ChannelId) =>
  state.histories.get(channelId)?.messages.map((m) => ({ messageId: m.messageId, text: m.text, state: encodeMessageState(m.state), failure: m.failure === undefined ? null : encodeFailureReason(m.failure) })) ?? null;

/** Notes in `made` what the client's last command to make a bot made. It holds one at a time, and a sequence records every one. */
export function noteMade(made: Record<string, string>, { making }: ClientState): void {
  if (making?.status === "made") made[making.commandId] = `${making.botId} ${making.channelId}`;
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
