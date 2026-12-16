// SPDX-License-Identifier: MPL-2.0
//
// What the iPhone's and the desktop's shell do alike: follow what Rust
// opened (`routes.ts` says which pages that makes), tell Rust when the
// user went back, the pages above the first one, the notice, and the
// recovery key that must be seen. A shell keeps its layout: where the
// room list is, its first page, where the notice sits.

import { effect, Text, untracked, View } from "nsh";
import { act, apply, lasting, notice, openRoom, openThread, recoveryKey } from "./bridge";
import { Conversation } from "./Conversation";
import { DraftsPage } from "./Drafts";
import { OpenPollsPage } from "./OpenPolls";
import { askWhen, RemindPage, RemindersPage } from "./Reminders";
import { EditsPage, EmojiPage, ForwardPage, PollPage, TextPage } from "./Pages";
import { RoomInfo } from "./RoomInfo";
import { type Page, pagesFor, wentBack } from "./routes";
import { ChangesPage } from "./Changes";
import { FindRoom, SearchPage } from "./Search";
import { SettingsPage } from "./Settings";

export type { Page };

/** What the shells need of a stack of pages (nsh's `createNavStack`). */
interface Stack<R> {
  routes(): readonly R[];
  setRoutes(routes: R[]): void;
  push(route: R): void;
  remove(route: R): void;
}

/** The pages follow what Rust has open; `root` is the stack's first page. */
export function followOpened<R extends { name: string }>(nav: Stack<R>, root: R): void {
  effect(() => {
    const next = pagesFor(untracked(nav.routes), root, openRoom(), openThread());
    if (next) nav.setRoutes(next);
  });
}

/** For a stack's `onChange`: the user went back, and Rust is told what
 * is no longer shown. */
export function tellWentBack({ routes }: { routes: readonly { name: string }[] }): void {
  const told = wentBack(routes, openRoom(), openThread());
  if (told) act(told);
}

/** A new recovery key is shown in the settings: one that was made and
 * never seen is lost. `show` brings the settings page up. */
export function showRecoveryKey<R extends { name: string }>(nav: Stack<R>, show: () => void): void {
  effect(() => {
    const routes = nav.routes();
    if (recoveryKey() && routes[routes.length - 1]?.name !== "settings") show();
  });
}

/** One of the pages both shells show. `home`: the room was left, back
 * to the shell's first page. */
export function page<R extends { name: string }>(route: Page, nav: Stack<R>, home: () => void) {
  const push = (made: Page) => nav.push(made as unknown as R);
  const back = () => nav.remove(route as unknown as R);
  // Back to the conversation shown, from every page above it.
  const toConversation = () => {
    const routes = untracked(nav.routes);
    const names = routes.map((open) => open.name);
    const at = Math.max(names.lastIndexOf("chat"), names.lastIndexOf("thread"));
    if (at >= 0) nav.setRoutes(routes.slice(0, at + 1));
  };
  switch (route.name) {
    case "chat":
      return <Conversation room={route.room} onInfo={() => push({ name: "info", room: route.room })} onPage={push} />;
    case "thread":
      return <Conversation room={route.room} thread={route.thread} onPage={push} />;
    case "info":
      return (
        <RoomInfo
          room={route.room}
          onPinned={() => act("open_pinned")}
          onSearch={() => push({ name: "search", everywhere: false })}
          onLeft={home}
        />
      );
    case "search":
      return (
        <SearchPage
          everywhere={route.everywhere}
          onDrafts={() => push({ name: "drafts" })}
          onPolls={() => push({ name: "polls" })}
          onReminders={() => push({ name: "reminders" })}
        />
      );
    case "drafts":
      return <DraftsPage onDone={back} onShown={toConversation} />;
    case "polls":
      return <OpenPollsPage onOpened={toConversation} />;
    case "reminders":
      return (
        <RemindersPage
          onOpened={toConversation}
          onAgain={(reminder) => {
                const of = { event_id: reminder.event_id, room: reminder.room };
                void askWhen(of, () => push({ name: "remind", ...of }));
              }}
        />
      );
    case "remind":
      return <RemindPage event_id={route.event_id} room={route.room} onDone={back} />;
    case "settings":
      return <SettingsPage onChanges={() => push({ name: "changes" })} />;
    case "changes":
      return <ChangesPage />;
    case "find":
      return <FindRoom onDone={back} />;
    case "forward":
      return <ForwardPage event_id={route.event_id} onDone={back} />;
    case "emoji":
      return (
        <EmojiPage
          reaction={!!route.event_id}
          onPick={(emoji) => {
            if (route.event_id) act("react", { event_id: route.event_id, key: emoji });
            else if (route.asked) apply({ type: "picked", asked: route.asked, emoji });
            back();
          }}
        />
      );
    case "poll":
      return <PollPage onDone={back} />;
    case "edits":
      return <EditsPage event_id={route.event_id} />;
    case "text":
      return <TextPage body={route.body} />;
  }
}

/** How long a notice stays by itself. */
const NOTICE_MS = 6000;

/** What Rust (or the shell) has to say, over the pages: it goes by
 * itself after a while, or at once when pressed. One said to stay
 * (`lasting`: the desktop's engine ended, so nothing done from then on
 * reaches Rust) is shown above it for as long as the window is there:
 * a later notice does not take its place, and a press does not end it. */
export function Notice(props: { class: string; style?: Record<string, number> }) {
  effect(() => {
    const shown = notice();
    if (!shown) return;
    const timer = setTimeout(() => apply({ type: "notice_gone", text: shown }), NOTICE_MS);
    return () => clearTimeout(timer);
  });
  const box = "rounded-2xl bg-card border border-border px-4 py-3";
  return () =>
    notice() || lasting() ? (
      <View class={`absolute gap-2 ${props.class}`} style={props.style}>
        {lasting() ? (
          <View testID="lasting" class={box}>
            <Text class="text-sm text-foreground">{lasting()}</Text>
          </View>
        ) : null}
        {notice() ? (
          <View role="button" onPress={() => apply({ type: "notice_gone", text: notice() ?? "" })} class={box}>
            <Text class="text-sm text-foreground">{notice()}</Text>
          </View>
        ) : null}
      </View>
    ) : null;
}
