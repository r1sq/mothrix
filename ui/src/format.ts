// SPDX-License-Identifier: MPL-2.0
//
// Times as a chat list shows them.

const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export function clock(ms: number): string {
  const date = new Date(ms);
  return `${date.getHours()}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/** A day as a divider names it: "Today", "Yesterday", a weekday within
 * the week, else the date. */
export function day(ms: number, now = Date.now()): string {
  const shown = when(ms, now);
  if (/^\d+:\d\d$/.test(shown)) return "Today";
  return shown;
}

/** Today's time, "Yesterday", a weekday within the week, else the date. */
export function when(ms: number, now = Date.now()): string {
  if (!ms) return "";
  const date = new Date(ms);
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const day = 24 * 60 * 60 * 1000;
  if (ms >= today.getTime()) return clock(ms);
  if (ms >= today.getTime() - day) return "Yesterday";
  if (ms >= today.getTime() - 6 * day) return days[date.getDay()];
  return `${date.getDate()}.${date.getMonth() + 1}.${String(date.getFullYear()).slice(2)}`;
}
