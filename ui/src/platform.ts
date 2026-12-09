// SPDX-License-Identifier: MPL-2.0
//
// Where the screens run, and how they reach Rust there: a `Transport`
// carries actions out and events in, and does what only the platform can
// (pick a file, show one, a notification). Two of them: the iPhone's
// Swift host (here) and the desktop's engine, a child process
// (`desktop/engine.ts`). `bridge.ts` uses the one set before `start`.

import { host } from "nsh";

/** How actions reach Rust, its events come back, and what the platform does. */
export interface Transport {
  /** Where it runs: what the platform can do differs (a camera, the classic screens). */
  platform: "ios" | "desktop";
  /** One action, as JSON. */
  send(json: string): void;
  /** Calls `handle` with each event, as JSON; then asks for everything (a snapshot). */
  start(handle: (json: string) => void): void;
  /** A room has news to notify (Rust decided: not the one being read),
   * and what to say of it. The iPhone's push does it there, and on Linux
   * the engine. */
  notify?(room: string, title: string, body: string): void;
  /** Bring the window to the front (a notification of the engine's was clicked). */
  raise?(): void;
  /** A file or picture to send into the open room. */
  pickToSend(what: "photo" | "file"): void;
  /** A new picture for a room, or for the account. */
  pickAvatar(target: { room: string } | { account: number }): void;
  /** The file the user asked to open is on disk (the desktop's engine
   * opened it itself). */
  showFile(path: string): void;
  /** A file saved and not opened (a kind the platform does not show). */
  keptFile(path: string): void;
  /** Take a photo to send (the iPhone's camera). */
  camera?(): void;
  /** Record a voice message: true once the microphone records. */
  voiceStart?(): Promise<boolean>;
  /** The recording ends, sent or not. */
  voiceEnd?(send: boolean): void;
  /** Back to the classic SwiftUI screens (the iPhone's). */
  classic?(): void;
}

/** Nothing comes of a host call that failed (no such handler, cancelled). */
const call = (name: string, data?: unknown) => void host.call(name, data).catch(() => {});

/** The iPhone's: the Swift host (ios/App/NshHost.swift). */
export const swiftHost: Transport = {
  platform: "ios",
  send: (json) => host.post("act", json),
  start(handle) {
    host.on<string>("event", handle);
    // The host answers with a fresh snapshot.
    host.post("ready");
  },
  pickToSend: (what) => call(what === "photo" ? "pickPhoto" : "pickFile"),
  pickAvatar: (target) => call("pickAvatar", target),
  // Quick Look.
  showFile: (path) => call("openFile", path),
  // The share sheet.
  keptFile: (path) => call("share", path),
  camera: () => call("camera"),
  voiceStart: () => host.call<boolean>("voiceStart").catch(() => false),
  voiceEnd: (send) => call(send ? "voiceSend" : "voiceCancel"),
  classic: () => host.post("classic"),
};

let transport: Transport = swiftHost;

/** Use another transport than the Swift host's (before `start`). */
export function useTransport(other: Transport) {
  transport = other;
}

/** The transport in use. */
export function platform(): Transport {
  return transport;
}

/** Running on the desktop (no camera, no voice messages, no classic screens). */
export function onDesktop(): boolean {
  return transport.platform === "desktop";
}
