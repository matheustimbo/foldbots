// Text a bot or the service chooses, made safe to place in the app's own layout.
import type { ElementType, HTMLAttributes, Ref } from "react";
import type { BotProfile } from "../core/gaps.ts";
import type { ClientState } from "../core/state.ts";

const segmenter = new Intl.Segmenter(undefined, { granularity: "grapheme" });
/** Controls, format characters (bidi overrides and isolates, zero widths, soft hyphen), line and paragraph separators. */
const INVISIBLE = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/gu;

/**
 * A name as the app shows it: one line, with no control or invisible character, so a name cannot
 * reorder the app's sentence around it, hide part of itself, or pass for another name with an
 * invisible difference. An emoji keeps the joiners inside it. Empty when nothing visible is left.
 */
export function displayName(name: string): string {
  let out = "";
  for (const { segment } of segmenter.segment(name)) {
    out += /\p{Extended_Pictographic}/u.test(segment) ? segment : segment.replace(INVISIBLE, " ");
  }
  return out.replace(/\s+/gu, " ").trim();
}

/** The first visible character of a name, for the avatar placeholder. */
export const initialOf = (name: string): string => segmenter.segment(name)[Symbol.iterator]().next().value?.segment ?? "";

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
  const clean = (bot: BotProfile): BotProfile => ({ ...bot, name: displayName(bot.name) || unnamed, role: displayName(bot.role) });
  return { ...state, space: state.space && { name: displayName(state.space.name) }, bots: state.bots.map(clean) };
}

/**
 * An element that holds text a bot or the service chose: its direction comes from its own
 * content, it is isolated from the text around it, and it wraps anywhere rather than overflow.
 */
export function Said({
  as: Tag = "span",
  className,
  ...rest
}: { as?: ElementType; className?: string; ref?: Ref<HTMLElement> } & HTMLAttributes<HTMLElement>) {
  return <Tag dir="auto" className={className === undefined ? "said" : `said ${className}`} {...rest} />;
}
