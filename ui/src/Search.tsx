// SPDX-License-Identifier: MPL-2.0
//
// Searching messages: in the open room or in all chats. A hit opens its
// room, scrolled to it (Rust's `show_hit`, then `reveal`). Above them the
// chats whose name has what is typed, as "Find a room" finds them (also
// those the unread view leaves out), found as it is typed. Until
// something is typed, the ways to the drafts (`Drafts.tsx`), to the
// open polls that wait for a vote (`OpenPolls.tsx`) and to the reminders
// (`Reminders.tsx`) are there.

import { computed, effect, List, signal, Text, untracked, View } from "nsh";
import { Input } from "nsh/base";
import {
  accounts,
  act,
  apply,
  ask,
  foundRooms,
  onDesktop,
  openRoom,
  remindersDue,
  room as roomOf,
  rooms,
  searchHits,
  type Room,
} from "./bridge";
import { Page } from "./Page";
import { when } from "./format";
import { header } from "./theme";

/** The rooms found by name for `query`, as Rust found them (the
 * terminal's filter: in the room list's order, invitations too, folds
 * and the unread view set aside) answering the last question (asked at
 * each change of the text): none until it answered. Only for this
 * query: the search page and "Find a room" both ask, and on the desktop
 * the one under the other is shown again. */
export function foundRoomList(query: string): Room[] {
  const told = foundRooms();
  if (!told || told.query !== query) return [];
  const all = rooms();
  return told.rooms.flatMap((key) => all.filter((room) => room.id === key));
}

/** A room found by its name, as the terminal's Ctrl+K: Enter opens the
 * first (an invitation asks first, as everywhere). */
export function FindRoom(props: { onDone: () => void }) {
  const query = signal("");
  effect(() => {
    const now = query();
    untracked(() => ask("find_room", { query: now }));
  });
  const found = computed(() => foundRoomList(query()));
  const open = (room: Room | undefined) => {
    if (!room) return;
    props.onDone();
    act("open", { room: room.id });
  };
  const several = () => accounts().length > 1;
  return (
    <Page headerStyle={header()} title="Find a room" headerBackTitle="">
      <View class="flex-1 bg-background">
        <View class="px-4 pt-3 pb-2">
          <Input
            testID="find"
            autoFocus
            placeholder="Its name"
            submitBehavior="submit"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={({ value }: { value: string }) => query.set(value)}
            onSubmit={() => open(found()[0])}
            class="h-10 rounded-xl bg-muted px-3 text-[17px] text-foreground"
          />
        </View>
        <List
          each={found()}
          class="flex-1"
          estimatedItemSize={48}
          keyExtractor={(room) => room.id}
        >
          {(room) => (
            <View role="button" onPress={() => open(room())} class="flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent">
              <Text class="flex-1 text-[16px] text-foreground line-clamp-1">{room().name}</Text>
              {several() ? <Text class="text-[13px] text-muted-foreground">{accounts()[room().account]?.label ?? ""}</Text> : null}
            </View>
          )}
        </List>
      </View>
    </Page>
  );
}

/** How many chats found by name the search page lists above the messages. */
const CHATS_FOUND = 6;

export function SearchPage(props: {
  everywhere: boolean;
  onDrafts?: () => void;
  onPolls?: () => void;
  onReminders?: () => void;
}) {
  const everywhere = signal(props.everywhere || !openRoom());
  const query = signal("");
  effect(() => {
    const now = query().trim();
    untracked(() => (now ? ask("find_room", { query: now }) : apply({ type: "forget", kind: "find_room", by: "" })));
  });
  const chats = computed(() => (query().trim() ? foundRoomList(query().trim()).slice(0, CHATS_FOUND) : []));
  const several = () => accounts().length > 1;
  // A new page: what an earlier one found is not shown.
  apply({ type: "forget", kind: "search", by: "" });
  // Each search is a question of its own: the answer to one before (other
  // words, the other place) is not taken when it comes late.
  const run = () => {
    const text = query().trim();
    if (text) ask("search", { text, everywhere: everywhere() });
  };
  const scope = (all: boolean, label: string) => (
    <View
      role="button"
      onPress={() => {
        everywhere.set(all);
        run();
      }}
      class={`flex-1 h-8 rounded-lg items-center justify-center ${everywhere() === all ? "bg-card" : ""}`}
    >
      <Text class={`text-[14px] ${everywhere() === all ? "text-foreground font-semibold" : "text-muted-foreground"}`}>{label}</Text>
    </View>
  );
  // On the iPhone the field is at the bottom, above the keyboard, where
  // the thumb is, and what is found grows upwards from it: the first
  // chat and the first message nearest. The desktop keeps it at the top.
  const below = !onDesktop();
  const field = (
    <View class={`gap-2 px-4 ${below ? "pt-2 pb-2 border-t border-border/60" : "pt-3 pb-2"}`}>
      {() =>
        openRoom() && below ? (
          <View class="flex-row rounded-xl bg-muted p-0.5">
            {scope(false, roomOf(openRoom())?.name ?? "This room")}
            {scope(true, "All chats")}
          </View>
        ) : null
      }
      <Input
        testID="search"
        autoFocus
        placeholder="Search chats and messages"
        returnKeyType="search"
        submitBehavior="submit"
        autoCapitalize="none"
        autoCorrect={false}
        onChange={({ value }: { value: string }) => query.set(value)}
        onSubmit={run}
        class="h-10 rounded-xl bg-muted px-3 text-[17px] text-foreground"
      />
      {() =>
        openRoom() && !below ? (
          <View class="flex-row rounded-xl bg-muted p-0.5">
            {scope(false, roomOf(openRoom())?.name ?? "This room")}
            {scope(true, "All chats")}
          </View>
        ) : null
      }
    </View>
  );
  const heading = (text: string, top: string) => (
    <Text class={`px-4 ${top} pb-1 text-[13px] font-semibold text-muted-foreground`}>{text}</Text>
  );
  const found = () =>
    chats().length ? (
      <View testID="chats-found" class="pb-1">
        {heading("Chats", "pt-2")}
        {(below ? chats().slice().reverse() : chats()).map((room) => (
          <View
            role="button"
            onPress={() => act("open", { room: room.id })}
            class="flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent"
          >
            <Text class="flex-1 text-[16px] text-foreground line-clamp-1">{room.name}</Text>
            {several() ? <Text class="text-[13px] text-muted-foreground">{accounts()[room.account]?.label ?? ""}</Text> : null}
          </View>
        ))}
        {!below && searchHits()?.hits.length ? heading("Messages", "pt-4") : null}
      </View>
    ) : null;
  // Where something is written and not sent is looked for here too:
  // offered until words are typed, beside the field.
  const way = (id: string, to: (() => void) | undefined, name: string, what: string) =>
    to && !query().trim() ? (
      <View
        testID={id}
        role="button"
        onPress={to}
        class="flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent"
      >
        <Text class="flex-1 text-[16px] text-foreground">{name}</Text>
        <Text class="text-[13px] text-muted-foreground">{what}</Text>
      </View>
    ) : null;
  const drafts = () => way("to-drafts", props.onDrafts, "Drafts", "written and not sent");
  // So are the polls one has not voted in.
  const polls = () => way("to-polls", props.onPolls, "Open polls", "waiting for your vote");
  // And the messages one asked to be reminded of: how many are due.
  const reminders = () =>
    way("to-reminders", props.onReminders, "Reminders", remindersDue() ? `${remindersDue()} due` : "messages to come back to");
  const hits = (
    <List
      // From the bottom up on the iPhone: the first hit is the lowest.
      inverted={below}
      each={searchHits()?.hits ?? []}
      class="flex-1"
      estimatedItemSize={64}
      keyExtractor={(hit) => `${hit.room_id}${hit.event_id}`}
      keyboardDismissMode="on-drag"
      empty={
        <View class="items-center p-10">
          <Text class="text-muted-foreground text-center">
            {searchHits()
              ? `No messages found for “${searchHits()!.query}”.`
              : "Return searches the messages."}
          </Text>
        </View>
      }
    >
      {(hit) => (
        <View
          role="button"
          onPress={() => act("show_hit", { room: hit().room_id, event_id: hit().event_id })}
          class="px-4 py-2.5 border-b border-border/60 active:bg-accent gap-0.5"
        >
          <View class="flex-row gap-2">
            <Text class="flex-1 line-clamp-1 text-[15px] font-semibold text-foreground">
              {hit().room_name} · {hit().sender}
            </Text>
            <Text class="text-[13px] text-muted-foreground">{when(hit().ts_ms)}</Text>
          </View>
          <Text class="line-clamp-2 text-[15px] text-muted-foreground">{hit().text}</Text>
        </View>
      )}
    </List>
  );
  return (
    <Page headerStyle={header()} title="Search" headerBackTitle="">
      {below ? (
        <View class="flex-1 bg-background pb-[env(keyboard-inset-height)]">
          {() => (chats().length && searchHits()?.hits.length ? heading("Messages", "pt-2") : null)}
          {hits}
          {found}
          {reminders}
          {polls}
          {drafts}
          <View class="pb-[env(safe-area-inset-bottom)]">{field}</View>
        </View>
      ) : (
        <View class="flex-1 bg-background">
          {field}
          {drafts}
          {polls}
          {reminders}
          {found}
          {hits}
        </View>
      )}
    </Page>
  );
}
