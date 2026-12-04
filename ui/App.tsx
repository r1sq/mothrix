// SPDX-License-Identifier: MPL-2.0
//
// mothrix's iPhone screens in nsh: the room list, conversations, threads,
// room info, search and settings on a native navigation stack. Rust
// decides what is open; these only show and ask.

import { effect, mount, Text, untracked, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { accounts, act, notice, openRoom, openThread, recoveryKey, start, started } from "./src/bridge";
import { Conversation, type Subpage } from "./src/Conversation";
import { EmojiPage, ForwardPage, PollPage } from "./src/Pages";
import { VerifySheet } from "./src/Verify";
import { RoomInfo } from "./src/RoomInfo";
import { RoomList } from "./src/RoomList";
import { SearchPage } from "./src/Search";
import { SettingsPage, Welcome } from "./src/Settings";
import { followTheme } from "./src/theme";

type Route =
  | { name: "rooms" }
  | { name: "chat"; room: string }
  | { name: "thread"; room: string; thread: string }
  | { name: "info"; room: string }
  | { name: "search"; everywhere: boolean }
  | { name: "settings" }
  | Subpage;

function App() {
  const nav = createNavStack<Route>([{ name: "rooms" }]);
  followTheme();
  start();

  const top = () => nav.routes()[nav.routes().length - 1];
  // Back from a page a conversation opened (it did what it was for).
  const back = (page: Route) => nav.remove(page);

  // A notice goes by itself after a while.
  effect(() => {
    const shown = notice();
    if (!shown) return;
    const timer = setTimeout(() => {
      if (notice() === shown) notice.set(null);
    }, 6000);
    return () => clearTimeout(timer);
  });

  // What Rust opened comes on top: a room (a tap, a notification, a
  // search hit, a new chat), a thread of it or its pinned messages. Only
  // what Rust says counts here, not the pages: a page the user went back
  // from is gone before Rust hears of it (`close` below), and reading the
  // pages here would bring it back, again and again.
  effect(() => {
    const room = openRoom();
    const thread = openThread();
    const routes = untracked(nav.routes);
    const chat = routes.find((route) => route.name === "chat");
    if (!room) {
      if (chat) nav.popToRoot();
      return;
    }
    if (!chat || chat.room !== room) {
      nav.setRoutes([
        { name: "rooms" },
        { name: "chat", room },
        ...(thread ? [{ name: "thread" as const, room, thread }] : []),
      ]);
      return;
    }
    const shown = routes.find((route) => route.name === "thread");
    if (thread && !(shown && shown.thread === thread)) {
      nav.setRoutes([...routes.filter((route) => route.name !== "thread"), { name: "thread", room, thread }]);
    } else if (!thread && shown) {
      nav.remove(shown);
    }
  });

  // A new recovery key is shown in the settings.
  effect(() => {
    if (recoveryKey() && top().name !== "settings") nav.push({ name: "settings" });
  });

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
          <NavStack
            state={nav}
            class="flex-1"
            onChange={({ routes }) => {
              // The user went back: Rust is told what is no longer shown.
              const thread = openThread();
              if (thread && !routes.some((route) => route.name === "thread")) act("close_thread");
              else if (!routes.some((route) => route.name === "chat") && openRoom()) act("close");
            }}
          >
            {(route) => {
              switch (route.name) {
                case "rooms":
                  return (
                    <RoomList
                      onSettings={() => nav.push({ name: "settings" })}
                      onSearch={() => nav.push({ name: "search", everywhere: true })}
                    />
                  );
                case "chat":
                  return (
                    <Conversation
                      room={route.room}
                      onInfo={() => nav.push({ name: "info", room: route.room })}
                      onPage={(page) => nav.push(page)}
                    />
                  );
                case "thread":
                  return <Conversation room={route.room} thread={route.thread} onPage={(page) => nav.push(page)} />;
                case "forward":
                  return <ForwardPage event_id={route.event_id} onDone={() => back(route)} />;
                case "emoji":
                  return (
                    <EmojiPage
                      onPick={(emoji) => {
                        act("react", { event_id: route.event_id, key: emoji });
                        act("used_emoji", { emoji });
                        back(route);
                      }}
                    />
                  );
                case "poll":
                  return <PollPage onDone={() => back(route)} />;
                case "info":
                  return (
                    <RoomInfo
                      room={route.room}
                      onPinned={() => act("open_pinned")}
                      onSearch={() => nav.push({ name: "search", everywhere: false })}
                      onLeft={() => nav.popToRoot()}
                    />
                  );
                case "search":
                  return <SearchPage everywhere={route.everywhere} />;
                case "settings":
                  return <SettingsPage />;
              }
            }}
          </NavStack>
        )
      }
      <VerifySheet />
      {() =>
        notice() ? (
          <View
            role="button"
            onPress={() => notice.set(null)}
            class="absolute left-4 right-4 rounded-2xl bg-card border border-border px-4 py-3"
            style={{ bottom: 96 }}
          >
            <Text class="text-sm text-foreground">{notice()}</Text>
          </View>
        ) : null
      }
    </View>
  );
}

mount(App);
