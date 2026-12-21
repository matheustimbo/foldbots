// A bot's face. It always sits beside the bot's visible name, so assistive technology skips it.
import type { BotId } from "@foldbots/client-contract";
import { Foldie, FoldieStill, type FoldieHandle } from "@foldbots/foldies";
import { memo, useCallback, useContext, useRef, useSyncExternalStore, type CSSProperties } from "react";
import type { BotActivity, BotColor } from "../core/gaps.ts";
import { faceOf, lookOf } from "./face.ts";
import { BotReactionsContext } from "./reactions.ts";

export interface AvatarProps {
  readonly botId: BotId;
  readonly name: string;
  readonly color: BotColor;
  readonly activity: BotActivity;
  /** The box in px: 36 conversation, 48 list and header, 78 or 102 pinned, 150 panel. */
  readonly size: number;
  /** Painted once, with no motion and no reactions: a face among many, as in the conversation log. */
  readonly still?: boolean;
}

export const Avatar = memo(function Avatar({ still = false, ...face }: AvatarProps) {
  if (still) {
    return (
      <FoldieStill className="avatar" style={sizeStyle(face.size)} look={lookOf(face.botId, face.color)} state={faceOf[face.activity]} name={face.name} size={face.size} decorative />
    );
  }
  return <LiveFace {...face} />;
});

function LiveFace({ botId, name, color, activity, size }: Omit<AvatarProps, "still">) {
  const reactions = useContext(BotReactionsContext);
  const face = useRef<FoldieHandle>(null);
  const subscribe = useCallback(
    (changed: () => void) => reactions.subscribe(botId, { react: (reaction) => face.current?.react(reaction), changed }),
    [reactions, botId],
  );
  const held = useSyncExternalStore(subscribe, () => reactions.held(botId));
  return (
    <Foldie
      ref={face}
      className="avatar"
      style={sizeStyle(size)}
      look={lookOf(botId, color)}
      state={faceOf[activity]}
      name={name}
      size={size}
      modifiers={held}
      decorative
      gestures="tap"
    />
  );
}

const sizeStyle = (size: number) => ({ "--avatar-size": `${size}px` }) as CSSProperties;
