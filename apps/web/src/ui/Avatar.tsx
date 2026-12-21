// A bot's face. It always sits beside the bot's visible name, so assistive technology skips it.
import type { Bot } from "@foldbots/client-contract";
import { Foldie, FoldieStill, type FoldieHandle } from "@foldbots/foldies";
import { memo, useCallback, useContext, useRef, useSyncExternalStore, type CSSProperties } from "react";
import { faceOf, lookOf } from "./face.ts";
import { BotReactionsContext } from "./reactions.ts";

export interface AvatarProps {
  readonly bot: Bot;
  /** The box in px: 36 conversation, 48 list and header, 78 or 102 pinned, 150 panel. */
  readonly size: number;
  /** Painted once, with no motion and no reactions: a face among many, as in the conversation log. */
  readonly still?: boolean;
}

/** Two bots draw the same face: the same bot, with the same name, look, and activity. */
export const sameFace = (a: Bot, b: Bot): boolean =>
  a.botId === b.botId && a.name === b.name && a.look === b.look && (a.activity === b.activity || faceOf(a.activity) === faceOf(b.activity));

export const Avatar = memo(
  function Avatar({ bot, size, still = false }: AvatarProps) {
    if (still) {
      return <FoldieStill className="avatar" style={sizeStyle(size)} look={lookOf(bot.look)} state={faceOf(bot.activity)} name={bot.name} size={size} decorative />;
    }
    return <LiveFace bot={bot} size={size} />;
  },
  (a, b) => a.size === b.size && a.still === b.still && sameFace(a.bot, b.bot),
);

function LiveFace({ bot, size }: { bot: Bot; size: number }) {
  const { botId } = bot;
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
      look={lookOf(bot.look)}
      state={faceOf(bot.activity)}
      name={bot.name}
      size={size}
      modifiers={held}
      decorative
      gestures="tap"
    />
  );
}

const sizeStyle = (size: number) => ({ "--avatar-size": `${size}px` }) as CSSProperties;
