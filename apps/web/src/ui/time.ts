import { Timestamp } from "@foldbots/client-contract";
import { useSyncExternalStore } from "react";
import { t } from "../i18n/index.ts";

const clock = new Intl.DateTimeFormat(t.locale, { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat(t.locale, { day: "2-digit", month: "2-digit" });

/** The contract checks a timestamp's shape, not the calendar: one can name a day that does not exist. */
const format = (formatter: Intl.DateTimeFormat, at: Timestamp): string => {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? "" : formatter.format(date);
};

const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** Calendar days from `at` to `now`, in local time: 0 today, 1 yesterday. */
const daysBefore = (at: Timestamp, now: Date) => Math.round((startOfDay(now) - startOfDay(new Date(at))) / 86_400_000);

/** "07:44" today, "ontem" yesterday, "19/12" before. */
export function shortTime(at: Timestamp, now: Date = new Date()): string {
  const days = daysBefore(at, now);
  if (days <= 0) return format(clock, at);
  if (days === 1) return t.time.yesterday;
  return format(day, at);
}

/** Whole minutes from `at` to `now` within the last hour, else null. */
function minutesAgo(at: Timestamp, now: Date): number | null {
  const minutes = Math.floor((now.getTime() - new Date(at).getTime()) / 60_000);
  return minutes < 60 ? Math.max(0, minutes) : null;
}

/** "agora", "há 4 min" within the hour, and then as `shortTime`. */
export function agoTime(at: Timestamp, now: Date): string {
  const minutes = minutesAgo(at, now);
  if (minutes === null) return shortTime(at, now);
  return minutes === 0 ? t.time.now : t.time.minutesAgo(minutes);
}

/** How long a request waits for the owner, as a sentence. */
export function since(at: Timestamp, now: Date): string {
  const minutes = minutesAgo(at, now);
  if (minutes === 0) return t.bot.waiting;
  return `${t.bot.waiting} ${minutes === null ? t.time.since(shortTime(at, now)) : t.time.minutesAgo(minutes)}`;
}

/** The label of a day in the conversation: "Hoje", "Ontem", "19/12". */
export function dayLabel(at: Timestamp, now: Date = new Date()): string {
  const days = daysBefore(at, now);
  if (days <= 0) return t.time.today;
  if (days === 1) return t.time.yesterdayLabel;
  return format(day, at);
}

export const clockTime = (at: Timestamp): string => format(clock, at);

export const sameDay = (a: Timestamp, b: Timestamp): boolean => new Date(a).toDateString() === new Date(b).toDateString();

export const now = (): Timestamp => Timestamp(new Date().toISOString());

const TICK_MS = 30_000;
const everyTick = (notify: () => void) => {
  const timer = setInterval(notify, TICK_MS);
  return () => clearInterval(timer);
};

/** The time now, to the half minute that ends next, so that "há 4 min" moves on by itself. */
export function useNow(): Date {
  return new Date(useSyncExternalStore(everyTick, () => Math.ceil(Date.now() / TICK_MS) * TICK_MS));
}
