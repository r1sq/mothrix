// SPDX-License-Identifier: MPL-2.0
//
// mothrix's iPhone screens in nsh: the room list and the conversation on a
// native navigation stack. Rust decides; these only show and ask.

import { effect, mount, Text, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { act, openRoom, start, started, notice } from "./src/bridge";
import { followTheme } from "./src/theme";
import { RoomList } from "./src/RoomList";
import { Conversation } from "./src/Conversation";
import { SettingsPage } from "./src/Settings";

type Route = { name: "rooms" } | { name: "chat"; room: string } | { name: "settings" };

function App() {
  const nav = createNavStack<Route>([{ name: "rooms" }]);
  followTheme();
  start();

  // A notice goes by itself after a while.
  effect(() => {
    const shown = notice();
    if (!shown) return;
    const timer = setTimeout(() => {
      if (notice() === shown) notice.set(null);
    }, 6000);
    return () => clearTimeout(timer);
  });

  // A room Rust opened (a tap, a notification, a command) comes on top.
  effect(() => {
    const room = openRoom();
    const top = nav.routes()[nav.routes().length - 1];
    if (room && !(top.name === "chat" && top.room === room)) {
      nav.setRoutes([{ name: "rooms" }, { name: "chat", room }]);
    } else if (!room && top.name === "chat") {
      nav.popToRoot();
    }
  });

  return (
    <View class="flex-1 bg-background">
      {() =>
        started() ? (
          <NavStack
            state={nav}
            class="flex-1"
            onChange={({ routes }) => {
              // Back to the list: the room is no longer in view.
              if (!routes.some((route) => route.name === "chat") && openRoom()) act("close");
            }}
          >
            {(route) =>
              route.name === "rooms" ? (
                <RoomList onSettings={() => nav.push({ name: "settings" })} />
              ) : route.name === "chat" ? (
                <Conversation room={route.room} />
              ) : (
                <SettingsPage />
              )
            }
          </NavStack>
        ) : (
          <View class="flex-1 items-center justify-center gap-3">
            <Text class="text-3xl font-semibold text-primary">mothrix</Text>
            <Text class="text-muted-foreground">starting…</Text>
          </View>
        )
      }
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
