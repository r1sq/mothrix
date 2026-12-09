// SPDX-License-Identifier: MPL-2.0
//
// The desktop's shortcuts: the terminal's keys that work everywhere, with
// the keys the config's `[keys]` gives them (the engine resolves them as
// the terminal does), bound in nsh's app-wide keymap. They work while
// the message box has the focus, as the terminal's do. A key the platform keeps (Ctrl+Q, Alt+F4, F11) stays
// the platform's.

import { effect, keymap } from "nsh";
import { Application } from "nsh/desktop";
import { settings, type Shortcut } from "../ui/src/bridge";

/** A key as nsh's keymap names it ("alt+s", "escape", "ctrl+plus"). */
function keystroke(key: string): string {
  if (key === "backtab") return "shift+tab";
  return key.replace(/(^|\+)esc$/, "$1escape").replace(/\+\+$|^\+$/, (plus) => (plus === "+" ? "plus" : "+plus"));
}

/** Keeps the keymap in step with the shortcuts' keys; `does` carries each
 * out by its name (quitting is the app's own). */
export function followShortcuts(does: Record<string, () => void>): void {
  const all: Record<string, () => void> = { ...does, quit: () => Application.quit() };
  effect(() => {
    const shortcuts: Shortcut[] = settings()?.shortcuts ?? [];
    const unbind: (() => void)[] = [];
    for (const shortcut of shortcuts) {
      const run = all[shortcut.name];
      if (!run) continue;
      for (const key of shortcut.keys) {
        try {
          // Before the focused message box (a rich editor, which takes
          // every key otherwise), and in text fields too: Alt+E there is
          // the emoji picker, as in the terminal. A key that edits text
          // cannot be one of them (core's rule refuses it).
          unbind.push(keymap.bind(keystroke(key), () => run(), { overFocused: true, when: "always" }));
        } catch {
          // The platform's key (or one nsh cannot bind): left to it.
        }
      }
    }
    return () => unbind.forEach((remove) => remove());
  });
}
