import type { Timestamp } from "@foldbots/client-contract";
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

/** The label of a day in the conversation: "Hoje", "ontem", "19/12". */
export function dayLabel(at: Timestamp, now: Date = new Date()): string {
  const days = daysBefore(at, now);
  if (days <= 0) return t.time.today;
  if (days === 1) return t.time.yesterday;
  return format(day, at);
}

export const clockTime = (at: Timestamp): string => format(clock, at);

export const sameDay = (a: Timestamp, b: Timestamp): boolean => new Date(a).toDateString() === new Date(b).toDateString();
