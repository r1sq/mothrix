// SPDX-License-Identifier: MPL-2.0
//
// mothrix on the desktop (Linux, Windows): the iPhone's nsh screens
// (ui/src) in one window, the room list beside the conversation. The
// accounts run in mothrix-engine (crates/mothrix-gui), started here as a
// child: actions go to its stdin, its events come back on stdout, both
// as JSON lines, the same JSON as the iPhone app's. It ends with the
// window (its stdin closes).

import { effect, mount, Notifications, Text, untracked, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { Application, currentWindow } from "nsh/desktop";
import proc, { platform, spawn } from "process";
import { act, accounts, notice, openRoom, openThread, room as roomOf, start, started, useTransport } from "../ui/src/bridge";
import { plain } from "../ui/src/format";
import { Conversation, type Subpage } from "../ui/src/Conversation";
import { EmojiPage, ForwardPage, PollPage } from "../ui/src/Pages";
import { RoomInfo } from "../ui/src/RoomInfo";
import { RoomList } from "../ui/src/RoomList";
import { SearchPage } from "../ui/src/Search";
import { SettingsPage, Welcome } from "../ui/src/Settings";
import { followTheme } from "../ui/src/theme";
import { desktopBack } from "../ui/src/Page";
import { VerifySheet } from "../ui/src/Verify";

// The engine, and its events: a line starting with "=" ends one, lines
// starting with "+" are the pieces of a long one before it.
useTransport({
  platform: "desktop",
  send: (json) => engine?.write(`${json}\n`),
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
      notice.set(`mothrix-engine ended (${result.error ?? result.signal ?? `code ${result.code}`}).`);
    });
    // The first snapshot comes by itself; this one is for a reload.
    engine.write("refresh\n");
    // A notification pressed opens its room (the window comes to the front).
    if (!engineNotifies) {
      // As JSON: a room's key is a server's word, and a line break in it
      // would start a line of its own.
      Notifications.on("press", ({ id }) => engine?.write(`clicked ${JSON.stringify(id)}\n`));
      void Notifications.requestPermission().catch(() => {});
    }
  },
  // The room's name, and its newest message as the text: read a moment
  // later, as the room list with it comes just after the news.
  notify(room, title) {
    setTimeout(() => {
      const entry = roomOf(room);
      const latest = entry?.latest;
      // A sender not known by name yet: the name part of the id.
      const name = latest?.sender.startsWith("@") ? latest.sender.slice(1).split(":")[0] : latest?.sender;
      const sender = latest && !entry?.is_dm ? `${name}: ` : "";
      const body = latest ? `${sender}${plain(latest.text)}` : "New messages";
      // On Linux the engine shows it (a click there does not activate
      // the GTK app, whose host opened an empty window for that).
      if (engineNotifies) engine?.write(`notify ${JSON.stringify({ room, title, body })}\n`);
      else void Notifications.show({ id: room, title, body }).catch(() => {});
    }, 300);
  },
  raise: () => raise?.(),
});
let engine: ReturnType<typeof spawn> | null = null;
/** Whether the engine shows the notifications (Linux), not nsh: a click on
 * one of nsh's presents its host's hidden placeholder window, empty, beside
 * ours (nsh 0.8's notifications.rs `invoked`). The engine's cannot bring
 * the window forward on Wayland, though (the click's activation token goes
 * to the engine). MOTHRIX_NSH_NOTIFICATIONS=1: nsh's after all. */
const engineNotifies = platform === "linux" && proc.env.MOTHRIX_NSH_NOTIFICATIONS !== "1";
/** Brings the main window forward (set once it is there). */
let raise: (() => void) | null = null;

type Detail =
  | { name: "none" }
  | { name: "chat"; room: string }
  | { name: "thread"; room: string; thread: string }
  | { name: "info"; room: string }
  | { name: "search"; everywhere: boolean }
  | { name: "settings" }
  | Subpage;

function Desktop() {
  // The app's main window (mount's root): a window of our own beside it
  // left it unopened, and it came up empty when a notification's press
  // brought the app to the front.
  const window = currentWindow();
  window.setBounds({ size: { width: 1180, height: 780 } });
  // The system asks the app to show itself (a notification pressed): this
  // window comes to the front. Without a listener nsh's host opened an
  // empty window of its own for it.
  raise = () => {
    window.show();
    window.focus();
  };
  Application.on("reopen", raise);
  // Whether the room shown is being read: news of it is not notified then.
  window.on("focusChange", ({ focused }) => engine?.write(`focus ${focused}\n`));
  const detail = createNavStack<Detail>([{ name: "none" }]);
  const rooms = createNavStack<{ name: "rooms" }>([{ name: "rooms" }]);
  followTheme();
  start();

  // What Rust opened shows on the right; only what Rust says counts (as
  // on the iPhone: a page gone back from must not come back).
  effect(() => {
    const room = openRoom();
    const thread = openThread();
    const routes = untracked(detail.routes);
    const chat = routes.find((route) => route.name === "chat");
    if (!room) {
      if (chat) detail.setRoutes([{ name: "none" }]);
      return;
    }
    if (!chat || chat.room !== room) {
      detail.setRoutes([
        { name: "none" },
        { name: "chat", room },
        ...(thread ? [{ name: "thread" as const, room, thread }] : []),
      ]);
      return;
    }
    const shown = routes.find((route) => route.name === "thread");
    if (thread && !(shown && shown.thread === thread)) {
      detail.setRoutes([...routes.filter((route) => route.name !== "thread"), { name: "thread", room, thread }]);
    } else if (!thread && shown) {
      detail.remove(shown);
    }
  });

  // Back, in the pages' own header: from anything but the conversation
  // (the room list is beside it) and the empty page.
  effect(() => {
    const top = detail.routes()[detail.routes().length - 1];
    desktopBack.set(top.name === "none" || top.name === "chat" ? null : () => detail.pop());
  });

  // Settings and search open on the right, over what is there; asked
  // again, the one already open comes back to the top (not another one).
  const show = (route: Detail) => {
    const routes = untracked(detail.routes);
    const at = routes.findIndex((open) => open.name === route.name);
    detail.setRoutes(at >= 0 ? routes.slice(0, at + 1) : [...routes, route]);
  };

  return (
    <View class="flex-1 bg-background">
      {() =>
        !started() ? (
          <View class="flex-1 items-center justify-center gap-3">
            <Text class="text-3xl font-semibold text-primary">mothrix</Text>
            <Text class="text-muted-foreground">starting…</Text>
          </View>
        ) : accounts().length === 0 ? (
          <Welcome />
        ) : (
          <View class="flex-1 flex-row">
            <View class="w-[360px] border-r border-border">
              <NavStack state={rooms} class="flex-1">
                {() => (
                  <RoomList
                    onSettings={() => show({ name: "settings" })}
                    onSearch={() => show({ name: "search", everywhere: true })}
                  />
                )}
              </NavStack>
            </View>
            <NavStack
              state={detail}
              class="flex-1"
              onChange={({ routes }) => {
                const thread = openThread();
                if (thread && !routes.some((route) => route.name === "thread")) act("close_thread");
                else if (!routes.some((route) => route.name === "chat") && openRoom()) act("close");
              }}
            >
              {(route) => {
                const back = () => detail.remove(route);
                switch (route.name) {
                  case "none":
                    return (
                      <View class="flex-1 items-center justify-center bg-background">
                        <Text class="text-muted-foreground">Choose a chat on the left.</Text>
                      </View>
                    );
                  case "chat":
                    return (
                      <Conversation
                        room={route.room}
                        onInfo={() => detail.push({ name: "info", room: route.room })}
                        onPage={(page) => detail.push(page)}
                      />
                    );
                  case "thread":
                    return <Conversation room={route.room} thread={route.thread} onPage={(page) => detail.push(page)} />;
                  case "info":
                    return (
                      <RoomInfo
                        room={route.room}
                        onPinned={() => act("open_pinned")}
                        onSearch={() => detail.push({ name: "search", everywhere: false })}
                        onLeft={() => detail.setRoutes([{ name: "none" }])}
                      />
                    );
                  case "search":
                    return <SearchPage everywhere={route.everywhere} />;
                  case "settings":
                    return <SettingsPage />;
                  case "forward":
                    return <ForwardPage event_id={route.event_id} onDone={back} />;
                  case "emoji":
                    return (
                      <EmojiPage
                        onPick={(emoji) => {
                          act("react", { event_id: route.event_id, key: emoji });
                          back();
                        }}
                      />
                    );
                  case "poll":
                    return <PollPage onDone={back} />;
                }
              }}
            </NavStack>
          </View>
        )
      }
      <VerifySheet />
      {() =>
        notice() ? (
          <View
            role="button"
            onPress={() => notice.set(null)}
            class="absolute right-4 bottom-4 w-[420px] rounded-2xl bg-card border border-border px-4 py-3"
          >
            <Text class="text-sm text-foreground">{notice()}</Text>
          </View>
        ) : null
      }
    </View>
  );
}

mount(Desktop);
