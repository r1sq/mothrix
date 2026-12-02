// SPDX-License-Identifier: MPL-2.0
//
// Times as a chat list shows them.

/** Markdown's marks taken out, for a one-line preview. */
export function plain(text: string): string {
  return text
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/(\*\*|__|~~|`+)/g, "")
    .replace(/(^|\s)[*_]([^*_]+)[*_]/g, "$1$2")
    .replace(/^#+\s*/, "");
}

const days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

export function clock(ms: number): string {
  const date = new Date(ms);
  return `${date.getHours()}:${String(date.getMinutes()).padStart(2, "0")}`;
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
