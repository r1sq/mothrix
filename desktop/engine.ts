// SPDX-License-Identifier: MPL-2.0
//
// The desktop's transport: mothrix-engine (crates/mothrix-gui), started
// here as a child. Actions go to its stdin, its events come back on
// stdout, both as JSON lines, the same JSON as the iPhone app's; a long
// event comes in pieces (lines starting with "+", then the one with "="
// that ends it). Besides actions it reads lines of its own (`refresh`,
// `focus`, `clicked`, `pick` …: crates/mothrix-gui/src/lines.rs). It ends
// with the window (its stdin closes).

import { Notifications } from "nsh";
import proc, { platform, spawn } from "process";
import { act, apply, type Transport } from "../ui/src/bridge";
import { lasting } from "../ui/src/Shell";

let engine: ReturnType<typeof spawn> | null = null;
/** Whether the engine shows the notifications (Linux), not nsh: a click on
 * one of nsh's presents its host's hidden placeholder window, empty, beside
 * ours (nsh 0.8's notifications.rs `invoked`). The engine's cannot bring
 * the window forward on Wayland, though (the click's activation token goes
 * to the engine). MOTHRIX_NSH_NOTIFICATIONS=1: nsh's after all. */
const engineNotifies = platform === "linux" && proc.env.MOTHRIX_NSH_NOTIFICATIONS !== "1";
/** Brings the main window forward (set once it is there). */
let raise: (() => void) | null = null;

/** A line of the engine's own (`focus true`), not an action. */
export function tellEngine(line: string): void {
  engine?.write(`${line}\n`);
}

/** What brings the window to the front when the engine asks (`raise`). */
export function onRaise(bring: () => void): void {
  raise = bring;
}

export const engineTransport: Transport = {
  platform: "desktop",
  send: (json) => tellEngine(json),
  start(handle) {
    let pieces = "";
    engine = spawn("mothrix-engine", [], { stdin: "pipe", lines: true });
    engine.on("stdout", (line) => {
      if (line.startsWith("+")) {
        pieces += line.slice(1);
      } else if (line.startsWith("=")) {
        const json = pieces + line.slice(1);
        pieces = "";
        handle(json);
      }
    });
    engine.on("stderr", (line) => console.warn(`mothrix-engine: ${line}`));
    engine.on("exit", (result) => {
      engine = null;
      const ended = `mothrix-engine ended (${result.error ?? result.signal ?? `code ${result.code}`}).`;
      lasting.set(ended);
      apply({ type: "say", text: ended });
    });
    // The first snapshot comes by itself; this one is for a reload.
    tellEngine("refresh");
    // A notification pressed opens its room (the window comes to the front).
    if (!engineNotifies) {
      // As JSON: a room's key is a server's word, and a line break in it
      // would start a line of its own.
      Notifications.on("press", ({ id }) => tellEngine(`clicked ${JSON.stringify(id)}`));
      void Notifications.requestPermission().catch(() => {});
    }
  },
  // A room's news, with what Rust says of it. On Linux the engine shows
  // it itself and this is never called (a click on one of nsh's does not
  // activate the GTK app, whose host opened an empty window for that).
  notify(room, title, body) {
    void Notifications.show({ id: room, title, body }).catch(() => {});
  },
  raise: () => raise?.(),
  // The engine opens the system's file dialog and sends what was picked
  // into the conversation this was asked in (`in_room`, `in_thread`).
  pickToSend: (what) => act("pick", { what }),
  pickAvatar: (target) => act("pick", { what: "avatar", ...target }),
  // The engine opened it already.
  showFile: () => {},
  keptFile: (path) => apply({ type: "say", text: `Saved: ${path}` }),
};
