import type { Timestamp } from "@foldbots/client-contract";
import { t } from "../i18n/index.ts";

const clock = new Intl.DateTimeFormat(t.locale, { hour: "2-digit", minute: "2-digit" });
const day = new Intl.DateTimeFormat(t.locale, { day: "2-digit", month: "2-digit" });

const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** "07:44" today, "ontem" yesterday, "19/12" before. */
export function shortTime(at: Timestamp, now: Date = new Date()): string {
  const date = new Date(at);
  const days = Math.round((startOfDay(now) - startOfDay(date)) / 86_400_000);
  if (days <= 0) return clock.format(date);
  if (days === 1) return t.time.yesterday;
  return day.format(date);
}

export const clockTime = (at: Timestamp): string => clock.format(new Date(at));
