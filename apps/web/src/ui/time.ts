import { Timestamp } from "@foldbots/client-contract";
import { useEffect, useState, useSyncExternalStore } from "react";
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

// A device

const hourOf = new Intl.DateTimeFormat(t.locale, { hour: "numeric" });
const weekday = new Intl.DateTimeFormat(t.locale, { weekday: "long" });
const dayAndMonth = new Intl.DateTimeFormat(t.locale, { day: "numeric", month: "short" });
/** The service writes when it last saw a device at most once an hour. */
const IN_USE_MINUTES = 60;

/** "5 nov", with the year when it is not this one, and never broken over two lines. */
function date(at: Timestamp, now: Date): string {
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return "";
  const part = (type: Intl.DateTimeFormatPartTypes) => (dayAndMonth.formatToParts(when).find((p) => p.type === type)?.value ?? "").replace(/\.$/, "");
  const year = when.getFullYear() === now.getFullYear() ? [] : [String(when.getFullYear())];
  return [part("day"), part("month"), ...year].join("\u00a0");
}

const isToday = (at: Timestamp, now: Date) => daysBefore(at, now) <= 0;

/** The day a device came in: "hoje", "5 nov". */
export const dayAdded = (at: Timestamp, now: Date): string => (isToday(at, now) ? t.time.todayWord : date(at, now));

/** "hoje, 10:26", "5 nov, 14:10". */
export const addedAt = (at: Timestamp, now: Date): string => `${dayAdded(at, now)}, ${format(clock, at)}`;

/** After "Entrou": "hoje, 10:26", "em 5 nov". */
export const cameIn = (at: Timestamp, now: Date): string => (isToday(at, now) ? addedAt(at, now) : t.time.onDay(date(at, now)));

/** After "Às" or "Em", the start of a sentence: "Às 10:26" today, and then "Em 5 nov, 14:10". */
export const cameInAt = (at: Timestamp, now: Date): string => (isToday(at, now) ? t.time.atClock(format(clock, at)) : t.time.onDate(addedAt(at, now)));

/** "hoje", "em 5 nov". */
export const onDay = (at: Timestamp, now: Date): string => (isToday(at, now) ? t.time.todayWord : t.time.onDay(date(at, now)));

/** "hoje às 14:20", "em 5 nov, 14:10". */
export const onDayAt = (at: Timestamp, now: Date): string => (isToday(at, now) ? t.time.dayAt(t.time.todayWord, format(clock, at)) : t.time.onDay(addedAt(at, now)));

/** When a device was last seen: null while it is in use, and then "hoje, 9h", "ontem", "sábado", "20 nov". */
export function lastSeen(at: Timestamp, now: Date): string | null {
  if (now.getTime() - new Date(at).getTime() < IN_USE_MINUTES * 60_000) return null;
  const days = daysBefore(at, now);
  if (days <= 0) return `${t.time.todayWord}, ${t.time.hour(hourOf.formatToParts(new Date(at)).find((p) => p.type === "hour")?.value ?? "")}`;
  if (days === 1) return t.time.yesterday;
  return days < 7 ? format(weekday, at).replace(/-feira$/, "") : date(at, now);
}

// A version of FoldBots

const wholeMonth = new Intl.DateTimeFormat(t.locale, { month: "long" });

/**
 * "23 de dezembro", never broken over two lines, with the year when it is not this one. Two versions of one day have the
 * hour too, or nothing would tell them apart: `other` is the one it is said beside.
 */
export function versionDate(at: Timestamp, now: Date, other?: Timestamp): string {
  const when = new Date(at);
  if (Number.isNaN(when.getTime())) return "";
  const year = when.getFullYear() === now.getFullYear() ? null : when.getFullYear();
  const date = t.time.dayOfMonth(when.getDate(), wholeMonth.format(when), year);
  return (other !== undefined && sameDay(at, other) ? `${date}, ${format(clock, at)}` : date).replaceAll(" ", "\u00a0");
}

/** After "Começou": "às 14:20", "em 27 dez, 23:50". */
export const beganAt = (at: Timestamp, now: Date): string => (isToday(at, now) ? t.time.byClock(format(clock, at)) : t.time.onDay(addedAt(at, now)));

/** "Hoje, 14:20", "27 dez, 23:50". */
export const noticedAt = (at: Timestamp, now: Date): string => (isToday(at, now) ? `${t.time.today}, ${format(clock, at)}` : addedAt(at, now));

/** "0:42", from whole seconds. */
export const minutesLeft = (seconds: number): string => `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`;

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

/** Whether `ms` passed since `at`. It turns true by itself. Null: there is nothing to wait for. `clock`: the one that `at` is on. */
export function useOnceAfter(at: number | null, ms: number, clock: () => number): boolean {
  const [over, setOver] = useState<number | null>(null);
  useEffect(() => {
    if (at === null) return;
    const timer = setTimeout(() => setOver(at), Math.max(0, at + ms - clock()));
    return () => clearTimeout(timer);
  }, [at, ms, clock]);
  return at !== null && over === at;
}
