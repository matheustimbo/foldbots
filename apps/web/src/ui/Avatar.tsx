// A bot's face. It always sits beside the bot's visible name, so assistive technology skips it.
import type { BotId } from "@foldbots/client-contract";
import { Foldie, type FoldieHandle } from "@foldbots/foldies";
import { useCallback, useContext, useRef, useSyncExternalStore, type CSSProperties } from "react";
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
}

export function Avatar({ botId, name, color, activity, size }: AvatarProps) {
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
      style={{ "--avatar-size": `${size}px` } as CSSProperties}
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
