// SPDX-License-Identifier: MPL-2.0
//
// mothrix's colour themes (Rust's `theme.rs`, sent with the settings) as
// nsh's design tokens, so that `bg-background`, `text-primary` and the
// others follow the theme the user picked.

import { effect, setTheme } from "nsh";
import { settings, type Palette } from "./bridge";

/** `#rrggbb` mixed with `#rrggbb`: `amount` of the second. */
export function mix(a: string, b: string, amount: number): string {
  const channel = (hex: string, at: number) => parseInt(hex.slice(at, at + 2), 16);
  const out = [1, 3, 5].map((at) =>
    Math.round(channel(a, at) * (1 - amount) + channel(b, at) * amount)
      .toString(16)
      .padStart(2, "0"),
  );
  return `#${out.join("")}`;
}

function tokens(p: Palette): Record<string, string | number> {
  const card = mix(p.background, p.fg, 0.06);
  const muted = mix(p.background, p.fg, 0.1);
  return {
    background: p.background,
    foreground: p.fg,
    card,
    "card-foreground": p.fg,
    popover: card,
    "popover-foreground": p.fg,
    primary: p.accent,
    "primary-foreground": p.background,
    secondary: muted,
    "secondary-foreground": p.fg,
    muted,
    "muted-foreground": p.dim,
    accent: p.selection_bg,
    "accent-foreground": p.selection_fg,
    destructive: p.error,
    border: p.border,
    input: p.border,
    ring: p.accent,
    radius: 14,
  };
}

/** Follow the theme Rust names in its settings. */
export function followTheme() {
  effect(() => {
    const palette = settings()?.theme;
    if (!palette) return;
    const values = tokens(palette);
    setTheme({ cssVars: { theme: values, light: values, dark: values } });
  });
}

/** The system header of a page in the theme's colours. */
export function header() {
  const palette = settings()?.theme;
  return palette
    ? { backgroundColor: palette.background, color: palette.fg, tintColor: palette.accent }
    : undefined;
}

/** A number for a name, the same every time. */
function hashOf(name: string): number {
  let hash = 0;
  for (const char of name) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  return hash;
}

/** A sender's colour: Rust's, or one of the theme's by the name. */
export function colorOf(name: string): string {
  const senders = settings()?.theme.senders ?? ["#f2c46d"];
  return senders[hashOf(name) % senders.length];
}

/** The background of an avatar without a picture (under its initials):
 * the name's colour running down into another of the theme's, with a
 * light disc to the upper right (as the pictures `dev/seed-avatars.py`
 * makes); the same for a name every time. */
export function avatarStyle(name: string): { backgroundColor: string; backgroundImage: string } {
  const senders = settings()?.theme.senders ?? ["#f2c46d"];
  const hash = hashOf(name);
  const first = hash % senders.length;
  // Another one where the theme has more than one.
  const step = senders.length > 1 ? 1 + (Math.floor(hash / senders.length) % (senders.length - 1)) : 0;
  const top = senders[first];
  const bottom = senders[(first + step) % senders.length];
  return {
    backgroundColor: top,
    backgroundImage: `radial-gradient(circle at 68% 32%, #ffffff4d 0, #ffffff4d 22%, #ffffff00 23%), linear-gradient(to bottom, ${top}, ${bottom})`,
  };
}
