// SEAM: a placeholder for the bot's face. packages/foldies builds the real one (body, face, fold
// and the eight activity signs). Replace this component's body with it and keep these props: the
// box is the same, so no layout moves.
import type { CSSProperties } from "react";
import type { BotActivity, BotColor } from "../core/gaps.ts";
import { initialOf } from "./text.tsx";

export interface AvatarProps {
  readonly name: string;
  readonly color: BotColor;
  readonly activity: BotActivity;
  /** The box in px: 36 conversation, 48 list and header, 78 or 102 pinned, 150 panel. */
  readonly size: number;
}

const foldColor: Record<BotActivity, string> = {
  idle: "var(--fb-color-cream)",
  working: "var(--fb-color-cream)",
  awaitingApproval: "var(--fb-color-accent)",
  asking: "var(--fb-color-accent)",
  done: "var(--fb-color-success)",
  paused: "var(--fb-color-text-muted)",
  error: "var(--fb-color-danger)",
  rateLimited: "var(--fb-color-cream)",
};

export function Avatar({ name, color, activity, size }: AvatarProps) {
  const style = {
    "--avatar-size": `${size}px`,
    "--avatar-body": activity === "paused" ? "var(--fb-color-paused)" : `var(--fb-bot-${color})`,
    "--avatar-fold": foldColor[activity],
  } as CSSProperties;
  return (
    <span className="avatar" style={style} data-activity={activity} aria-hidden="true">
      <span className="avatar-initial">{initialOf(name)}</span>
    </span>
  );
}
