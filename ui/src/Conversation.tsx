// SPDX-License-Identifier: MPL-2.0
//
// A conversation: messages as bubbles (own ones on the right), grouped by
// sender, with replies, reactions and pictures; the message box below.
// Long-pressing a message offers what Rust says can be done to it.

import { Clipboard, computed, Image, List, openUrl, signal, Text, View, effect, windowSize, type InputRef } from "nsh";
import { ContextMenu, Input, NavPage } from "nsh/base";
import {
  act,
  favourites,
  items,
  pictures,
  room as roomOf,
  typing,
  unsent,
  type Block,
  type Message,
  type Poll,
} from "./bridge";
import { colorOf, header } from "./theme";

function time(ms: number): string {
  const date = new Date(ms);
  return `${date.getHours()}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/** A message's key in the list: its event id, which stays; the SDK's
 * item key (`key`) only while it is being sent (no id yet). */
function keyOf(m: Message): string {
  return m.event_id || `local:${m.key}`;
}

/** The key of a message's row: its key and what changes its look. nsh
 * 0.8 keeps a row's content while its key stays (a reaction did not show),
 * so a changed message comes as a new row, measured anew. */
function rowKey(m: Message): string {
  const reactions = m.reactions.map((r) => `${r.key}${r.count}${r.mine ? "+" : ""}`).join(",");
  const poll = typeof m.kind === "object" ? JSON.stringify(m.kind.Poll.answers.map((a) => a.voters.length)) : "";
  return [keyOf(m), m.body.length, m.edited, m.pending, m.failed, m.thread?.[0] ?? 0, reactions, poll, !!m.image].join("|");
}

/** Whether the message at `index` (oldest first) follows one of the same
 * sender closely: one group, the name shown once. */
function continues(list: Message[], index: number): boolean {
  const before = list[index - 1];
  const message = list[index];
  return (
    !!before &&
    before.sender_id === message.sender_id &&
    typeof before.kind === "string" &&
    ["Text", "Emote", "Notice", "Media"].includes(before.kind) &&
    message.ts_ms - before.ts_ms < 5 * 60 * 1000
  );
}

/** Rust's blocks of a message (styled runs, code blocks) as native text. */
function Blocks(props: { blocks: Block[]; own: boolean }) {
  const color = props.own ? "text-primary-foreground" : "text-foreground";
  const link = props.own ? "underline text-primary-foreground" : "underline text-primary";
  const runClass = (styles: string[]) =>
    [
      styles.includes("bold") || styles.includes("heading") ? "font-semibold" : "",
      styles.includes("italic") ? "italic" : "",
      styles.includes("strike") ? "line-through" : "",
      styles.includes("code") ? "font-mono text-[14px]" : "",
      styles.includes("quote") ? "opacity-80" : "",
    ].join(" ");
  return (
    <View class="gap-1.5">
      {props.blocks.map((block) =>
        block.type === "code" ? (
          <View class={`rounded-lg px-2.5 py-2 ${props.own ? "bg-black/15" : "bg-muted"}`}>
            <Text class={`font-mono text-[13px] ${color}`}>{block.content}</Text>
          </View>
        ) : (
          <Text class={`text-[16px] leading-[21px] ${color}`}>
            {block.runs.map((run) =>
              run.link ? (
                <Text class={`${runClass(run.styles)} ${link}`} onPress={() => openUrl(run.link!)}>
                  {run.text}
                </Text>
              ) : (
                <Text class={runClass(run.styles)}>{run.text}</Text>
              ),
            )}
          </Text>
        ),
      )}
    </View>
  );
}

function Centered(props: { text: string; pill?: boolean }) {
  return (
    <View class="items-center px-6 py-2">
      <View class={props.pill ? "rounded-full bg-muted px-3 py-1" : ""}>
        <Text class="text-[12px] text-muted-foreground text-center">{props.text}</Text>
      </View>
    </View>
  );
}

function Reactions(props: { message: Message; own: boolean }) {
  return (
    <View class={`flex-row flex-wrap gap-1 mt-1 ${props.own ? "justify-end" : ""}`}>
      {props.message.reactions.map((reaction) => (
        <View
          role="button"
          onPress={() => act("react", { event_id: props.message.event_id, key: reaction.key })}
          class={`flex-row items-center gap-1 rounded-full px-2 py-0.5 border ${
            reaction.mine ? "bg-accent border-primary" : "bg-muted border-border"
          }`}
        >
          <Text class="text-[13px]">{reaction.key}</Text>
          <Text class="text-[12px] text-muted-foreground">{reaction.count}</Text>
        </View>
      ))}
    </View>
  );
}

function Bubble(props: {
  message: Message;
  first: boolean;
  onReply: (message: Message) => void;
}) {
  const m = props.message;
  const own = m.is_own;
  const picture = () => pictures()[m.event_id];
  const menu = () => {
    const can = m.can;
    const entries: any[] = [];
    if (can.react) {
      entries.push({
        id: "reactions",
        label: "",
        inline: true,
        items: favourites()
          .slice(0, 6)
          .map((emoji) => ({ id: `react:${emoji}`, label: emoji })),
      });
    }
    if (can.reply) entries.push({ id: "reply", label: "Reply", icon: "arrowshape.turn.up.left" });
    if (can.thread) entries.push({ id: "thread", label: "Thread", icon: "bubble.left.and.bubble.right" });
    if (can.copy) entries.push({ id: "copy", label: "Copy", icon: "doc.on.doc" });
    if (can.open_media) entries.push({ id: "open", label: "Open", icon: "arrow.up.forward.square" });
    if (can.pin) entries.push({ id: "pin", label: m.pinned ? "Unpin" : "Pin", icon: "pin" });
    if (can.delete) entries.push({ id: "delete", label: "Delete", icon: "trash", destructive: true });
    return entries;
  };
  const choose = ({ id }: { id: string }) => {
    if (id.startsWith("react:")) act("react", { event_id: m.event_id, key: id.slice(6) });
    else if (id === "reply") props.onReply(m);
    else if (id === "thread") act("open_thread", { event_id: m.event_id });
    else if (id === "copy") void Clipboard.writeText(m.body);
    else if (id === "open") act("open_media", { event_id: m.event_id });
    else if (id === "pin") act("toggle_pin", { event_id: m.event_id });
    else if (id === "delete") act("delete", { event_id: m.event_id });
  };
  const bubbleClass = own
    ? "bg-primary rounded-[20px] rounded-br-md"
    : "bg-card rounded-[20px] rounded-bl-md border border-border";
  const textClass = own ? "text-primary-foreground" : "text-foreground";
  return (
    <View class={`px-3 ${props.first ? "pt-2.5" : "pt-0.5"} ${own ? "items-end" : "items-start"}`}>
      {!own && props.first ? (
        <Text class="text-[12px] font-semibold ml-3 mb-0.5" style={{ color: m.sender_color || colorOf(m.sender_name) }}>
          {m.sender_name}
        </Text>
      ) : null}
      <ContextMenu
        items={menu()}
        onSelect={choose}
        trigger={
          <View
            class={`px-3.5 py-2 ${bubbleClass} ${m.pending ? "opacity-60" : ""}`}
            style={{ maxWidth: Math.round(windowSize().width * 0.78) }}
          >
            {m.reply ? (
              <View class={`border-l-2 pl-2 mb-1 ${own ? "border-primary-foreground/60" : "border-primary"}`}>
                <Text class={`line-clamp-1 text-[12px] font-semibold ${own ? "text-primary-foreground" : "text-primary"}`}>
                  {m.reply[0]}
                </Text>
                <Text class={`line-clamp-2 text-[13px] ${own ? "text-primary-foreground/80" : "text-muted-foreground"}`}>
                  {m.reply[1]}
                </Text>
              </View>
            ) : null}
            {() =>
              m.image && picture() ? (
                <Image src={picture()} class="w-60 h-60 rounded-xl mb-1" style={{ objectFit: "cover" }} />
              ) : null
            }
            {m.kind === "Media" && !m.image ? (
              <Text class={`text-[16px] ${textClass}`}>📎 {m.body}</Text>
            ) : m.kind === "Media" ? (
              m.caption ? <Text class={`text-[16px] ${textClass}`}>{m.caption}</Text> : null
            ) : m.kind === "Emote" ? (
              <Text class={`text-[16px] italic ${textClass}`}>* {m.sender_name} {m.body}</Text>
            ) : m.blocks.length ? (
              <Blocks blocks={m.blocks} own={own} />
            ) : (
              <Text class={`text-[16px] leading-[21px] ${textClass}`}>{m.body}</Text>
            )}
            <View class="flex-row justify-end gap-1 mt-0.5">
              {m.edited ? <Text class={`text-[11px] ${own ? "text-primary-foreground/70" : "text-muted-foreground"}`}>edited</Text> : null}
              <Text class={`text-[11px] ${own ? "text-primary-foreground/70" : "text-muted-foreground"}`}>
                {m.failed ? "not sent" : time(m.ts_ms)}
              </Text>
            </View>
          </View>
        }
      />
      {m.reactions.length ? <Reactions message={m} own={own} /> : null}
      {m.thread ? (
        <View role="button" onPress={() => act("open_thread", { event_id: m.event_id })} class="mt-1 mx-3">
          <Text class="text-[13px] font-semibold text-primary">
            {m.thread[0]} {m.thread[0] === 1 ? "reply" : "replies"} ›
          </Text>
        </View>
      ) : null}
    </View>
  );
}

function PollCard(props: { message: Message }) {
  const poll = (props.message.kind as { Poll: Poll }).Poll;
  const total = Math.max(1, poll.voter_count);
  const shown = poll.results_visible || poll.is_ended;
  return (
    <View class="px-3 pt-2.5 items-start">
      <View class="w-[85%] rounded-[20px] bg-card border border-border p-3.5 gap-2">
        <Text class="text-[12px] font-semibold" style={{ color: props.message.sender_color }}>
          {props.message.sender_name} · {poll.is_ended ? "poll ended" : poll.max_selections > 1 ? "poll, several answers" : "poll"}
        </Text>
        <Text class="text-[17px] font-semibold text-foreground">{poll.question}</Text>
        {poll.answers.map((answer) => {
          const share = shown ? answer.voters.length / total : 0;
          return (
            <View
              role="button"
              onPress={() => !poll.is_ended && act("vote", { event_id: props.message.event_id, answer: answer.id })}
              class={`rounded-xl border overflow-hidden ${answer.self_voted ? "border-primary" : "border-border"}`}
            >
              <View class="absolute left-0 top-0 bottom-0 bg-primary/25" style={{ width: `${Math.round(share * 100)}%` }} />
              <View class="flex-row items-center justify-between px-3 py-2.5">
                <Text class={`text-[16px] text-foreground ${answer.is_winner && poll.is_ended ? "font-semibold" : ""}`}>
                  {answer.self_voted ? "✓ " : ""}{answer.text}
                </Text>
                {shown ? <Text class="text-[14px] text-muted-foreground">{answer.voters.length}</Text> : null}
              </View>
            </View>
          );
        })}
        <Text class="text-[12px] text-muted-foreground">
          {poll.voter_count} {poll.voter_count === 1 ? "vote" : "votes"}{shown ? "" : " · results when it ends"}
        </Text>
      </View>
    </View>
  );
}

function Row(props: { message: Message; first: boolean; onReply: (m: Message) => void }) {
  const m = props.message;
  if (typeof m.kind === "object") return <PollCard message={m} />;
  switch (m.kind) {
    case "DateDivider":
      return <Centered text={m.body} pill />;
    case "ReadMarker":
      return (
        <View class="flex-row items-center gap-2 px-4 py-2">
          <View class="flex-1 h-px bg-primary" />
          <Text class="text-[11px] font-semibold text-primary">NEW</Text>
          <View class="flex-1 h-px bg-primary" />
        </View>
      );
    case "State":
      return <Centered text={m.body} />;
    case "Redacted":
      return <Centered text={`${m.sender_name} deleted a message`} />;
    case "Undecryptable":
      return <Centered text={`${m.sender_name}: could not decrypt this message yet`} />;
    default:
      return <Bubble message={m} first={props.first} onReply={props.onReply} />;
  }
}

function Composer(props: { replying: () => Message | null; done: () => void }) {
  // The box keeps its own text (a round trip per key would lose keys);
  // this follows it, and the ref empties or fills it.
  const text = signal("");
  let box: InputRef | undefined;
  const replaceText = (value: string) => {
    box?.setSelection(0, text().length);
    box?.insertText(value);
  };
  const height = signal(36);
  // Others are told when writing starts and stops, not at every key.
  let writing = false;
  const tellWriting = (now: boolean) => {
    if (now !== writing) {
      writing = now;
      act("typing", { active: now });
    }
  };
  // A message Rust gave back unsent comes back into the box.
  effect(() => {
    const back = unsent();
    if (back) {
      replaceText(back.text);
      unsent.set(null);
    }
  });
  const send = () => {
    const body = text().trim();
    if (!body) return;
    const reply = props.replying();
    if (reply) act("reply", { event_id: reply.event_id, text: body });
    else act("send", { text: body });
    replaceText("");
    text.set("");
    props.done();
    tellWriting(false);
  };
  return (
    <View class="border-t border-border bg-background pb-[env(safe-area-inset-bottom)]">
      {() => {
        const reply = props.replying();
        return reply ? (
          <View class="flex-row items-center gap-2 px-4 pt-2">
            <View class="flex-1 border-l-2 border-primary pl-2">
              <Text class="text-[12px] font-semibold text-primary">Reply to {reply.sender_name}</Text>
              <Text class="line-clamp-1 text-[13px] text-muted-foreground">{reply.body}</Text>
            </View>
            <View role="button" onPress={props.done} class="p-2">
              <Text class="text-muted-foreground">✕</Text>
            </View>
          </View>
        ) : null;
      }}
      <View class="flex-row items-end gap-2 px-3 py-2">
        <Input
          ref={(ref: InputRef) => (box = ref)}
          multiline
          placeholder="Message"
          submitBehavior="newline"
          onChange={({ value }: { value: string }) => {
            text.set(value);
            tellWriting(value.length > 0);
          }}
          onContentSizeChange={({ size }: { size: { height: number } }) => height.set(Math.min(120, Math.max(36, size.height + 16)))}
          class="flex-1 rounded-[18px] border border-border bg-card px-3.5 py-2 text-[16px] text-foreground"
          style={{ height: height() }}
        />
        <View
          role="button"
          onPress={send}
          class={`w-9 h-9 rounded-full items-center justify-center ${text().trim() ? "bg-primary" : "bg-muted"}`}
        >
          <Text class={`text-[18px] font-bold ${text().trim() ? "text-primary-foreground" : "text-muted-foreground"}`}>↑</Text>
        </View>
      </View>
    </View>
  );
}

export function Conversation(props: { room: string }) {
  const replying = signal<Message | null>(null);
  const newestFirst = computed(() => items().slice().reverse());
  // The messages that start a group (their sender's name above them).
  const firsts = computed(() => {
    const list = items();
    return new Set(list.filter((_, index) => !continues(list, index)).map(keyOf));
  });
  const title = () => roomOf(props.room)?.name ?? "";
  const subtitle = () => {
    const names = typing();
    return names.length ? `${names.join(", ")} ${names.length === 1 ? "is" : "are"} writing…` : "";
  };
  return (
    <NavPage headerStyle={header()} title={title()} headerBackTitle="Chats">
      <View class="flex-1 bg-background pb-[env(keyboard-inset-height)]">
        {/* Newest first, laid out from the bottom: the end stays in view
            as messages come, and older ones load at the top. */}
        <List
          each={newestFirst()}
          class="flex-1"
          inverted
          estimatedItemSize={56}
          keyboardDismissMode="interactive"
          keyExtractor={(m, index) => rowKey(m) || `${index}`}
          onLoadMore={() => act("load_older")}
          contentClass="pt-2"
        >
          {(item) => (
            // One fixed view per cell, its content following the item the
            // cell shows now (nsh's documented row form).
            <View>
              {() => (
                <Row message={item()} first={firsts().has(keyOf(item()))} onReply={(m) => replying.set(m)} />
              )}
            </View>
          )}
        </List>
        {() => (subtitle() ? <Text class="px-4 pb-1 text-[12px] text-muted-foreground">{subtitle()}</Text> : null)}
        <Composer replying={replying} done={() => replying.set(null)} />
      </View>
    </NavPage>
  );
}
