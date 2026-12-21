// Text a bot or the service chooses, made safe to place in the app's own layout.
import type { ElementType, HTMLAttributes, ReactNode, Ref } from "react";
import type { Bot, Channel } from "@foldbots/client-contract";
import type { ClientState } from "../core/model.ts";

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
/** Controls, format characters (bidi overrides and isolates, zero widths, soft hyphen), line and paragraph separators. */
const INVISIBLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu;
const PICTURE = /\p{Extended_Pictographic}/u;
const JOINER = "\u200D";

/**
 * A name as the app shows it: one line, with no control or invisible character, so a name cannot
 * reorder the app's sentence around it, hide part of itself, or pass for another name with an
 * invisible difference. An emoji keeps the joiners inside it. Empty when nothing visible is left.
 */
export function displayName(name: string): string {
  let out = "";
  for (const { segment } of segmenter.segment(name)) out += PICTURE.test(segment) ? segment : segment.replace(INVISIBLE, " ");
  return out.replace(/\s+/gu, " ").trim();
}

/**
 * What a request says, whole, as the contract asks: each character that could hide or reorder
 * the rest is written out, as `\u{202E}`. Only the joiners inside an emoji stay as they are.
 */
export function inFull(text: string): string {
  if (text.search(INVISIBLE) < 0) return text;
  const written = (c: string) => `\\u{${(c.codePointAt(0) ?? 0).toString(16).toUpperCase()}}`;
  let out = "";
  for (const { segment } of segmenter.segment(text)) {
    out += PICTURE.test(segment) ? segment.replace(INVISIBLE, (c) => (c === JOINER ? c : written(c))) : segment.replace(INVISIBLE, written);
  }
  return out;
}

/**
 * Wraps a name placed inside one of the app's sentences (a visible string or an attribute) in a
 * first-strong isolate, so its direction cannot leak into the sentence.
 */
export const isolate = (text: string): string => `\u2068${text}\u2069`;

/**
 * The state with every name and label the service or a bot chose cleaned for display. The core
 * keeps what the service sent; the views see only this.
 */
export function forDisplay(state: ClientState, unnamed: string): ClientState {
  const cleanBot = (bot: Bot): Bot => ({ ...bot, name: displayName(bot.name) || unnamed, role: displayName(bot.role) });
  const cleanChannel = (channel: Channel): Channel => ({ ...channel, name: channel.name === null ? null : displayName(channel.name) });
  return {
    ...state,
    space: state.space && { name: displayName(state.space.name) },
    bots: state.bots.map(cleanBot),
    channels: state.channels.map(cleanChannel),
  };
}

type SaidProps = { as?: ElementType; className?: string; ref?: Ref<HTMLElement> } & HTMLAttributes<HTMLElement>;

/**
 * An element that holds text a bot or the service chose: its direction comes from its own
 * content, it is isolated from the text around it, and it wraps anywhere rather than overflow.
 */
export function Said({ as: Tag = "span", className, ...rest }: SaidProps) {
  return <Tag dir="auto" className={className === undefined ? "said" : `said ${className}`} {...rest} />;
}

/**
 * A command or a path as the machine takes it: every character in the order it is stored, left to
 * right, in the fixed-width font.
 */
export function Exact({ children }: { children: string }): ReactNode {
  return (
    <code dir="ltr" className="exact fb-text-command">
      {inFull(children)}
    </code>
  );
}
