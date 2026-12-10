// SPDX-License-Identifier: MPL-2.0
//
// Searching messages: in the open room or in all chats. A hit opens its
// room, scrolled to it (Rust's `show_hit`, then `reveal`). Above them the
// chats whose name has what is typed, as "Find a room" finds them (also
// those the unread view leaves out), found as it is typed.

import { computed, effect, List, signal, Text, untracked, View } from "nsh";
import { Input } from "nsh/base";
import { accounts, act, apply, ask, foundRooms, openRoom, room as roomOf, rooms, searchHits, type Room } from "./bridge";
import { Page } from "./Page";
import { when } from "./format";
import { header } from "./theme";

/** The rooms found by name for what is typed, as Rust found them (the
 * terminal's filter: in the room list's order, invitations too, folds
 * and the unread view set aside) answering the last question (asked at
 * each change of the text): none until it answered. */
export function foundRoomList(): Room[] {
  const told = foundRooms();
  if (!told) return [];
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
  const found = computed(() => foundRoomList());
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

export function SearchPage(props: { everywhere: boolean }) {
  const everywhere = signal(props.everywhere || !openRoom());
  const query = signal("");
  effect(() => {
    const now = query().trim();
    untracked(() => (now ? ask("find_room", { query: now }) : apply({ type: "forget", kind: "find_room", by: "" })));
  });
  const chats = computed(() => (query().trim() ? foundRoomList().slice(0, CHATS_FOUND) : []));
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
  return (
    <Page headerStyle={header()} title="Search" headerBackTitle="">
      <View class="flex-1 bg-background">
        <View class="gap-2 px-4 pt-3 pb-2">
          <Input
            testID="search"
            autoFocus
            placeholder="Search chats and messages"
            returnKeyType="search"
            submitBehavior="submit"
            autoCapitalize="none"
            onChange={({ value }: { value: string }) => query.set(value)}
            onSubmit={run}
            class="h-10 rounded-xl bg-muted px-3 text-[17px] text-foreground"
          />
          {() =>
            openRoom() ? (
              <View class="flex-row rounded-xl bg-muted p-0.5">
                {scope(false, roomOf(openRoom())?.name ?? "This room")}
                {scope(true, "All chats")}
              </View>
            ) : null
          }
        </View>
        {() =>
          chats().length ? (
            <View class="pb-1">
              <Text class="px-4 pt-2 pb-1 text-[13px] font-semibold text-muted-foreground">Chats</Text>
              {chats().map((room) => (
                <View
                  role="button"
                  onPress={() => act("open", { room: room.id })}
                  class="flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent"
                >
                  <Text class="flex-1 text-[16px] text-foreground line-clamp-1">{room.name}</Text>
                  {several() ? <Text class="text-[13px] text-muted-foreground">{accounts()[room.account]?.label ?? ""}</Text> : null}
                </View>
              ))}
              {searchHits()?.hits.length ? (
                <Text class="px-4 pt-4 pb-1 text-[13px] font-semibold text-muted-foreground">Messages</Text>
              ) : null}
            </View>
          ) : null
        }
        <List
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
      </View>
    </Page>
  );
}
