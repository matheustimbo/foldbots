// A channel by the faces of its bots, in the box of one face.
import type { Channel } from "@foldbots/client-contract";
import { FoldieStill } from "@foldbots/foldies";
import { botById, type ClientState } from "../core/model.ts";
import { smallLookOf } from "./face.ts";

/** Up to four faces fit. Past them, three and how many more. */
const FIT = 4;
/** The size of each face in px, for one, two, and more, in Lume's 39 px row box. */
const sizeFor = (faces: number) => (faces === 1 ? 34 : faces === 2 ? 24 : 18);

export function ChannelFaces({ state, channel }: { state: ClientState; channel: Pick<Channel, "botIds"> }) {
  const bots = channel.botIds.flatMap((id) => botById(state, id) ?? []);
  const shown = bots.length > FIT ? bots.slice(0, FIT - 1) : bots;
  const size = sizeFor(shown.length);
  return (
    <span className="channel-faces" data-faces={shown.length} aria-hidden="true">
      {shown.map((bot) => (
        <FoldieStill key={bot.botId} className="channel-face" look={smallLookOf(bot.look)} state="idle" name={bot.name} size={size} decorative />
      ))}
      {bots.length > FIT && <span className="channel-more fb-text-clock">+{bots.length - shown.length}</span>}
      {bots.length === 0 && <span className="channel-none fb-text-title">#</span>}
    </span>
  );
}
