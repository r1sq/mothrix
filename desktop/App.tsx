// SPDX-License-Identifier: MPL-2.0
//
// mothrix on the desktop (Linux, Windows): the iPhone's nsh screens
// (ui/src) in one window, the room list beside the conversation. The
// accounts run in mothrix-engine (crates/mothrix-gui), the transport of
// `engine.ts`.

import { computed, effect, mount, Text, untracked, View } from "nsh";
import { createNavStack, NavStack } from "nsh/base";
import { Application, currentWindow } from "nsh/desktop";
import moth from "./assets/moth.png";
import { useMoth } from "../ui/src/moth";
import { accounts, act, openRoom, settings, start, started, useTransport } from "../ui/src/bridge";
import { engineTransport, onRaise, tellEngine } from "./engine";
import { toNewestMessage } from "../ui/src/Conversation";
import { askBox } from "../ui/src/MessageBox";
import { chooseAccount, RoomList } from "../ui/src/RoomList";
import { followShortcuts } from "./Shortcuts";
import { Welcome } from "../ui/src/Settings";
import { followOpened, Notice, type Page, page, showRecoveryKey, tellWentBack } from "../ui/src/Shell";
import { followTheme } from "../ui/src/theme";
import { Asking } from "../ui/src/Ask";
import { desktopBack } from "../ui/src/Page";
import { VerifySheet } from "../ui/src/Verify";

useTransport(engineTransport);
useMoth(moth);

type Detail = { name: "none" } | Page;

function Desktop() {
  // The app's main window (mount's root): a window of our own beside it
  // left it unopened, and it came up empty when a notification's press
  // brought the app to the front.
  const window = currentWindow();
  window.setBounds({ size: { width: 1180, height: 780 } });
  // The system asks the app to show itself (a notification pressed): this
  // window comes to the front. Without a listener nsh's host opened an
  // empty window of its own for it.
  const raise = () => {
    window.show();
    window.focus();
  };
  onRaise(raise);
  Application.on("reopen", raise);
  // Whether the room shown is being read: news of it is not notified then.
  window.on("focusChange", ({ focused }) => tellEngine(`focus ${focused}`));
  const none: Detail = { name: "none" };
  const detail = createNavStack<Detail>([none]);
  const rooms = createNavStack<{ name: "rooms" }>([{ name: "rooms" }]);
  followTheme();
  start();
  // What Rust opened shows on the right.
  followOpened(detail, none);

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
  // A new recovery key shows in the settings, as on the iPhone.
  showRecoveryKey(detail, () => show({ name: "settings" }));

  followShortcuts({
    settings: () => show({ name: "settings" }),
    search: () => show({ name: "search", everywhere: true }),
    find_room: () => show({ name: "find" }),
    accounts: () => void chooseAccount(),
    unread: () => act("unread_only", { value: !(untracked(settings)?.unread_only ?? false) }),
    emoji: () => askBox("emoji"),
    format: () => askBox("format"),
    bottom: () => toNewestMessage(),
    room_info: () => {
      const room = untracked(openRoom);
      if (room) show({ name: "info", room });
    },
    // Rust's order, as the terminal goes round them.
    theme: () => act("next_theme"),
    // The room above or below the open one: Rust's rule (round at the
    // ends, past invitations, which a second open would join).
    previous_room: () => act("open_neighbour", { down: false }),
    next_room: () => act("open_neighbour", { down: true }),
    // The next unread chat: of the pass through unread chats while one
    // runs, else of the list as it is (Rust's rule too).
    next_unread: () => act("open_next_unread"),
  });

  // Only whether there is an account: the accounts are told anew with
  // every change of one (its sync's state, so each time the app comes
  // back), and read as they are here, every page was made again then,
  // the conversation shown with them.
  const signedOut = computed(() => accounts().length === 0);
  return (
    <View class="flex-1 bg-background">
      {() =>
        !started() ? (
          <View class="flex-1 items-center justify-center gap-3">
            <Text class="text-3xl font-semibold text-primary">mothrix</Text>
            <Text class="text-muted-foreground">starting…</Text>
          </View>
        ) : signedOut() ? (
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
              onChange={tellWentBack}
            >
              {(route) =>
                route.name === "none" ? (
                  <View class="flex-1 items-center justify-center bg-background">
                    <Text class="text-muted-foreground">Choose a chat on the left.</Text>
                  </View>
                ) : (
                  page(route, detail, () => detail.setRoutes([none]))
                )
              }
            </NavStack>
          </View>
        )
      }
      <VerifySheet />
      <Notice class="right-4 bottom-4 w-[420px]" />
      <Asking />
    </View>
  );
}

mount(Desktop);
