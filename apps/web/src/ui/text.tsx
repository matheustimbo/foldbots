// Text a bot or the service chooses, made safe to place in the app's own layout.
import type { ElementType, HTMLAttributes, ReactNode, Ref } from "react";
import type { Bot, Channel } from "@foldbots/client-contract";
import type { ClientState } from "../core/model.ts";
import { INVISIBLE } from "./invisible.ts";

/**
 * An emoji as Unicode recommends it, whose joiners and variation selectors are part of the picture,
 * or a character a reader may not see. Spaces of other widths are ordinary in prose.
 */
const EMOJI_OR_HIDDEN = new RegExp(`(\\p{RGI_Emoji})|(?!\\p{Zs})[${INVISIBLE}]`, "gv");
const HIDDEN_OR_SPACE = new RegExp(`[${INVISIBLE}]`, "gv");

const written = (c: string) => `\\u{${(c.codePointAt(0) ?? 0).toString(16).toUpperCase()}}`;

/**
 * A name as the app shows it: one line, with no character a reader may not see, so a name cannot
 * reorder the app's sentence around it or hide part of itself. Two names that differ only in such
 * characters show the same, as two equal names do. An emoji keeps the joiners inside it. Empty
 * when nothing visible is left.
 */
export const displayName = (name: string): string =>
  name
    .replace(EMOJI_OR_HIDDEN, (_, emoji?: string) => emoji ?? " ")
    .replace(/\s+/gu, " ")
    .trim();

/**
 * What a request says, whole, as the contract asks: each character that could hide or reorder
 * the rest is written out, as `\u{202E}`. Only what is inside an emoji stays as it is.
 */
export const inFull = (text: string): string => text.replace(EMOJI_OR_HIDDEN, (c, emoji?: string) => emoji ?? written(c));

/** A command or a path: every character a reader may not see is written out, in an emoji too, and any space but the common one. */
export const exactly = (text: string): string => text.replace(HIDDEN_OR_SPACE, written);

/**
 * Wraps a name placed inside one of the app's sentences (a visible string or an attribute) in a
 * first-strong isolate, so its direction cannot leak into the sentence.
 */
export const isolate = (text: string): string => `\u2068${text}\u2069`;

/**
 * The state with every name and label the service or a bot chose cleaned for display. The core
 * keeps what the service sent; the views see only this.
 */
export function forDisplay(state: ClientState, unnamed: string, unnamedDevice: string): ClientState {
  const cleanDevice = <T extends { readonly name: string }>(device: T): T => ({ ...device, name: displayName(device.name) || unnamedDevice });
  const cleanFace = <T extends { readonly name: string; readonly job?: string }>(bot: T): T => {
    const { job = "", ...rest } = bot;
    const does = displayName(job);
    return { ...rest, name: displayName(bot.name) || unnamed, ...(does === "" ? {} : { job: does }) } as T;
  };
  // One that cannot work until the owner does something shows as stopped, whatever keeps it.
  const activityOf = ({ activity, trouble }: Bot): Bot["activity"] => (trouble === undefined || activity === "paused" ? activity : "error");
  const cleanBot = (bot: Bot): Bot => ({ ...cleanFace(bot), role: displayName(bot.role), activity: activityOf(bot) });
  const cleanChannel = (channel: Channel): Channel => ({ ...channel, name: channel.name === null ? null : displayName(channel.name) });
  return {
    ...state,
    space: state.space && { name: displayName(state.space.name) },
    bots: state.bots.map(cleanBot),
    channels: state.channels.map(cleanChannel),
    devices: state.devices && state.devices.map(cleanDevice),
    removed: state.removed.map(cleanDevice),
    spaces: state.spaces.map((space) => ({ ...space, name: displayName(space.name) })),
    removedBots: state.removedBots && state.removedBots.map(cleanFace),
    faces: new Map([...state.faces].map(([botId, face]) => [botId, cleanFace(face)])),
    removedNotices: state.removedNotices.map((each) => ({ ...each, bot: cleanFace(each.bot) })),
  };
}

type SaidProps = { as?: ElementType; className?: string | undefined; ref?: Ref<HTMLElement> } & HTMLAttributes<HTMLElement>;

/**
 * An element that holds text a bot or the service chose: its direction comes from its own
 * content, it is isolated from the text around it, and it wraps anywhere rather than overflow.
 */
export function Said({ as: Tag = "span", className, ...rest }: SaidProps) {
  return <Tag dir="auto" className={className === undefined ? "said" : `said ${className}`} {...rest} />;
}

/** A bot by what it does, when its owner said so, and then its name, smaller. Else by its name. */
export function BotName({ bot: { job, name }, beside = "fb-text-aside", ...rest }: SaidProps & { bot: Bot; /** The text of the name after the job. */ beside?: string }) {
  if (job === undefined) return <Said {...rest}>{name}</Said>;
  return (
    <Said {...rest}>
      <Said>{job}</Said> <Said className={`beside ${beside}`}>{name}</Said>
    </Said>
  );
}

/** A bot in one of the app's sentences: by what it does, or by its name. */
export const calledBy = ({ job, name }: Bot): string => job ?? name;

/** A bot in a label read aloud: what it does and its name. */
export const spokenName = ({ job, name }: Bot): string => (job === undefined ? name : `${job}, ${name}`);

/**
 * A command or a path as the machine takes it: every character in the order it is stored, left to
 * right, in the fixed-width font.
 */
export function Exact({ children }: { children: string }): ReactNode {
  return (
    <code dir="ltr" className="exact fb-text-command">
      {exactly(children)}
    </code>
  );
}
