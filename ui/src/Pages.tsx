// SPDX-License-Identifier: MPL-2.0
//
// Pages a conversation opens above itself: forwarding a message into
// another room, every emoji for a reaction or the message box, a new
// poll, a message's earlier versions, and its text to select a part of.
// Rust checks what is sent (a poll's answers, where a message may go).

import { Clipboard, computed, effect, Scroll, signal, Text, untracked, View, windowSize } from "nsh";
import { AlertDialog, Input, Switch } from "nsh/base";
import { accounts, act, apply, ask, editHistory, emojiGroups, favourites, forwardTargets, foundEmoji, place, pollMade, rooms, type Room } from "./bridge";
import { clock, day } from "./format";
import { Page } from "./Page";
import { Group, Row } from "./Settings";
import { header } from "./theme";

const field = "h-11 rounded-xl bg-muted px-3 text-[17px] text-foreground";

/** The rooms a message can go to for what is typed, as Rust listed them
 * (joined ones, no spaces, found by name; the open room's account's
 * first) answering the last question (asked at each change of the
 * text): none until it answered. */
export function forwardList(): Room[] {
  const told = forwardTargets();
  if (!told) return [];
  const all = rooms();
  return told.rooms.flatMap((key) => all.filter((room) => room.id === key)).slice(0, 80);
}

/** Forwarding a message: a room picked from Rust's list. */
export function ForwardPage(props: { event_id: string; onDone: () => void }) {
  const query = signal("");
  effect(() => {
    const now = query();
    untracked(() => ask("forward_targets", { query: now }));
  });
  const found = computed(() => forwardList());
  // With several accounts, whose room it is (a copy goes out as that account).
  const where = (room: Room) => {
    const account = accounts().length > 1 ? accounts()[room.account]?.label : undefined;
    return [room.is_dm ? "direct" : "", account ?? ""].filter(Boolean).join(" · ");
  };
  // Where the message was seen: it is forwarded from there, or not at
  // all (another chat may be shown by the time the question is answered).
  const begunIn = untracked(place);
  const send = async (room: Room) => {
    const answer = await AlertDialog.show({
      title: `Forward to ${room.name}?`,
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "ok", label: "Forward", role: "default" },
      ],
    });
    if (answer.action !== "ok") return;
    act("forward", { event_id: props.event_id, room: room.id }, begunIn);
    props.onDone();
  };
  return (
    <Page headerStyle={header()} title="Forward to" headerBackTitle="">
      <View class="flex-1 bg-background">
        <View class="px-4 pt-3 pb-1">
          <Input
            class={field}
            placeholder="Room or person"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={({ value }: { value: string }) => query.set(value)}
          />
        </View>
        <Scroll class="flex-1" contentClass="pb-12">
          {() => (
            <Group title="Rooms">
              {found().map((room, index) => (
                <Row label={room.name} value={where(room)} onPress={() => void send(room)} last={index === found().length - 1} />
              ))}
            </Group>
          )}
        </Scroll>
      </View>
    </Page>
  );
}

/** The emoji found for what is typed, as Rust found them (every word
 * typed, in any order; whole words first, the favourites first among
 * equals: the terminal's picker's order) answering the last question
 * (asked at each change of the text): none until it answered. */
export function emojiFound(): string[] {
  return foundEmoji()?.emoji ?? [];
}

/** Every emoji by group, the favourites first; with words typed, what
 * Rust found for them. */
export function EmojiPage(props: { reaction: boolean; onPick: (emoji: string) => void }) {
  const query = signal("");
  effect(() => {
    const now = query().trim();
    untracked(() => (now ? ask("find_emoji", { query: now }) : apply({ type: "forget", kind: "find_emoji", by: "" })));
  });
  const cell = Math.floor((windowSize().width - 24) / 8);
  const shown = computed(() => {
    if (query().trim()) return [{ title: "Found", emoji: emojiFound() }];
    return [
      { title: "Taken most", emoji: favourites() },
      ...emojiGroups().map((group) => ({ title: group.title, emoji: group.emoji.map(([emoji]) => emoji) })),
    ];
  });
  return (
    <Page headerStyle={header()} title={props.reaction ? "Reaction" : "Emoji"} headerBackTitle="">
      <View class="flex-1 bg-background">
        <View class="px-4 pt-3 pb-1">
          <Input
            class={field}
            placeholder="Find an emoji"
            autoCapitalize="none"
            autoCorrect={false}
            onChange={({ value }: { value: string }) => query.set(value)}
          />
        </View>
        <Scroll class="flex-1" contentClass="px-3 pb-12">
          {() =>
            shown().map((group) =>
              group.emoji.length ? (
                <View class="pt-3">
                  <Text class="px-1 pb-1 text-[13px] text-muted-foreground">{group.title.toUpperCase()}</Text>
                  <View class="flex-row flex-wrap">
                    {group.emoji.map((emoji) => (
                      <View
                        role="button"
                        accessibilityLabel={emoji}
                        onPress={() => props.onPick(emoji)}
                        class="items-center justify-center rounded-lg active:bg-accent"
                        style={{ width: cell, height: cell }}
                      >
                        <Text class="text-[28px]">{emoji}</Text>
                      </View>
                    ))}
                  </View>
                </View>
              ) : null,
            )
          }
        </Scroll>
      </View>
    </Page>
  );
}

/** The versions of an edited message, newest first; asked from Rust. */
export function EditsPage(props: { event_id: string }) {
  ask("edit_history", { event_id: props.event_id });
  // The answer to this page's question (the last one asked).
  const versions = () => editHistory()?.versions ?? null;
  return (
    <Page headerStyle={header()} title="Earlier versions" headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="px-4 pb-12">
        <View selectable>{() => {
          const all = versions();
          if (!all) return <Text class="pt-6 text-center text-muted-foreground">Loading…</Text>;
          if (!all.length) return <Text class="pt-6 text-center text-muted-foreground">The versions could not be loaded.</Text>;
          return all
            .map((version, index) => (
              <View class="pt-4 gap-1">
                <Text class="text-[13px] text-muted-foreground">
                  {index === 0 ? "As sent" : index === all.length - 1 ? "Now" : `Edit ${index}`} · {day(version.ts_ms)} {clock(version.ts_ms)}
                </Text>
                <View class="rounded-xl bg-card border border-border px-3.5 py-2.5">
                  <Text class="text-[16px] leading-[21px] text-foreground">{version.body}</Text>
                </View>
              </View>
            ))
            .reverse();
        }}</View>
      </Scroll>
    </Page>
  );
}

/** A message's text to select a part of and copy it. */
export function TextPage(props: { body: string }) {
  const selected = signal("");
  return (
    <Page headerStyle={header()} title="Select text" headerBackTitle="">
      <View class="flex-1 bg-background">
        <Scroll class="flex-1" contentClass="px-4 pt-4 pb-12">
          <View selectable onSelectionChange={({ text }) => selected.set(text)}>
            <Text class="text-[17px] leading-[24px] text-foreground">{props.body}</Text>
          </View>
        </Scroll>
        <View class="border-t border-border px-4 py-3">
          {() => (
            <View
              role="button"
              onPress={() => void Clipboard.writeText(selected() || props.body)}
              class="h-11 rounded-xl bg-primary items-center justify-center"
            >
              <Text class="text-[16px] font-semibold text-primary-foreground">{selected() ? "Copy selection" : "Copy all"}</Text>
            </View>
          )}
        </View>
      </View>
    </Page>
  );
}

/** A new poll: the question, its answers, one or several, results now or at the end. */
export function PollPage(props: { onDone: () => void }) {
  const question = signal("");
  // The fields keep their own text (drawn again only when one is added).
  const texts: string[] = ["", ""];
  const count = signal(2);
  const multiple = signal(false);
  const hidden = signal(false);
  // Where the poll was begun: it goes there, or nowhere (another chat, or
  // the room instead of its thread, may be shown by the time it is sent).
  const begunIn = untracked(place);
  // Rust says whether it is one: until then the page stays, with all
  // that was typed (and Create pressed twice makes one poll).
  let asking = false;
  const problem = signal("");
  const create = () => {
    if (asking) return;
    asking = true;
    problem.set("");
    ask("create_poll", { question: question(), answers: texts, multiple: multiple(), hidden: hidden() }, "", begunIn);
  };
  effect(() => {
    const made = pollMade();
    if (!made || !asking) return;
    asking = false;
    untracked(() => (made.problem === null ? props.onDone() : problem.set(made.problem)));
  });
  const toggle = (label: string, value: () => boolean, set: (v: boolean) => void, last: boolean) => (
    <Row label={label} last={last}>
      <Switch
        checked={value()}
        onChange={() => set(!value())}
        accessibilityLabel={label}
        hitSlop={8}
        trackClass="w-[51px] h-[31px] rounded-full p-[2px] bg-muted checked:bg-primary transition-colors duration-200"
        thumbClass="w-[27px] h-[27px] rounded-full bg-white shadow-sm checked:translate-x-5 transition-transform duration-200"
      />
    </Row>
  );
  return (
    <Page
      headerStyle={header()}
      title="New poll"
      headerBackTitle=""
      headerRight={
        <View role="button" onPress={create}>
          <Text class="text-primary font-semibold">Create</Text>
        </View>
      }
    >
      <Scroll class="flex-1 bg-background" contentClass="pb-12" keyboardDismissMode="interactive">
        <View class="gap-2 px-4 pt-4">
          {() => (problem() ? <Text class="px-1 text-[15px] text-destructive">{problem()}</Text> : null)}
          <Text class="px-1 text-[13px] text-muted-foreground">QUESTION</Text>
          <Input class={field} placeholder="What do you ask?" onChange={({ value }: { value: string }) => question.set(value)} />
          <Text class="px-1 pt-3 text-[13px] text-muted-foreground">ANSWERS</Text>
          {() =>
            Array.from({ length: count() }, (_, index) => (
              <Input
                class={field}
                placeholder={`Answer ${index + 1}`}
                defaultValue={texts[index]}
                onChange={({ value }: { value: string }) => (texts[index] = value)}
              />
            ))
          }
          <View
            role="button"
            onPress={() => {
              texts.push("");
              count.set(texts.length);
            }}
            class="px-1 py-2"
          >
            <Text class="text-primary text-[16px]">+ Another answer</Text>
          </View>
        </View>
        <Group title="How">
          {() => toggle("Several answers", multiple, (v) => multiple.set(v), false)}
          {() => toggle("Results only when it ends", hidden, (v) => hidden.set(v), true)}
        </Group>
      </Scroll>
    </Page>
  );
}
