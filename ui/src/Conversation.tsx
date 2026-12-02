// SPDX-License-Identifier: MPL-2.0
//
// A conversation: messages as bubbles (own ones on the right), grouped by
// sender, with replies, reactions and pictures; the message box below.
// Long-pressing a message offers what Rust says can be done to it.

import { Clipboard, Image, List, signal, Text, View, effect } from "nsh";
import { ContextMenu, Input, NavPage, TextView } from "nsh/base";
import {
  act,
  favourites,
  items,
  pictures,
  room as roomOf,
  typing,
  unsent,
  type Message,
} from "./bridge";
import { colorOf } from "./theme";

function time(ms: number): string {
  const date = new Date(ms);
  return `${date.getHours()}:${String(date.getMinutes()).padStart(2, "0")}`;
}

/** Whether `message` follows one of the same sender closely (one group). */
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
          <View class={`max-w-[80%] px-3.5 py-2 ${bubbleClass} ${m.pending ? "opacity-60" : ""}`}>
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
            ) : (
              <TextView
                markdown={m.body}
                links="open"
                classes={{ paragraph: `text-[16px] leading-[21px] ${textClass}`, code: "font-mono text-[14px]" }}
              />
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

function Poll(props: { message: Message }) {
  const kind = props.message.kind as Extract<Message["kind"], { Poll: unknown }>;
  const poll = kind.Poll;
  return (
    <View class="px-3 pt-2.5 items-start">
      <View class="w-[85%] rounded-[20px] bg-card border border-border p-3.5 gap-2">
        <Text class="text-[12px] font-semibold" style={{ color: props.message.sender_color }}>
          {props.message.sender_name} · poll{poll.ended ? " (ended)" : ""}
        </Text>
        <Text class="text-[16px] font-semibold text-foreground">{poll.question}</Text>
        {poll.answers.map((answer) => (
          <View
            role="button"
            onPress={() => !poll.ended && act("vote", { event_id: props.message.event_id, answer: answer.id })}
            class={`flex-row justify-between rounded-xl px-3 py-2 border ${
              answer.mine ? "border-primary bg-accent" : "border-border bg-muted"
            }`}
          >
            <Text class="text-foreground">{answer.text}</Text>
            <Text class="text-muted-foreground">{answer.votes}</Text>
          </View>
        ))}
      </View>
    </View>
  );
}

function Row(props: { list: Message[]; index: number; onReply: (m: Message) => void }) {
  const m = props.list[props.index];
  if (typeof m.kind === "object") return <Poll message={m} />;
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
      return <Bubble message={m} first={!continues(props.list, props.index)} onReply={props.onReply} />;
  }
}

function Composer(props: { replying: () => Message | null; done: () => void }) {
  const text = signal("");
  const height = signal(36);
  // A message Rust gave back unsent comes back into the box.
  effect(() => {
    const back = unsent();
    if (back) {
      text.set(back.text);
      unsent.set(null);
    }
  });
  const send = () => {
    const body = text().trim();
    if (!body) return;
    const reply = props.replying();
    if (reply) act("reply", { event_id: reply.event_id, text: body });
    else act("send", { text: body });
    text.set("");
    props.done();
    act("typing", { active: false });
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
          value={text()}
          multiline
          placeholder="Message"
          submitBehavior="newline"
          onChange={({ value }: { value: string }) => {
            text.set(value);
            act("typing", { active: value.length > 0 });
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
  const title = () => roomOf(props.room)?.name ?? "";
  const subtitle = () => {
    const names = typing();
    return names.length ? `${names.join(", ")} ${names.length === 1 ? "is" : "are"} writing…` : "";
  };
  return (
    <NavPage title={title()} headerBackTitle="Chats">
      <View class="flex-1 bg-background pb-[env(keyboard-inset-height)]">
        <List
          each={items()}
          class="flex-1"
          alignment="bottom"
          initialScrollAtEnd
          estimatedItemSize={56}
          keyboardDismissMode="interactive"
          maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 80, animated: true }}
          keyExtractor={(m, index) => m.key || m.event_id || `${index}`}
          onLoadMoreAtStart={() => act("load_older")}
          contentClass="pb-2"
        >
          {(item, index) => () => <Row list={items()} index={index()} onReply={(m) => replying.set(m)} />}
        </List>
        {() => (subtitle() ? <Text class="px-4 pb-1 text-[12px] text-muted-foreground">{subtitle()}</Text> : null)}
        <Composer replying={replying} done={() => replying.set(null)} />
      </View>
    </NavPage>
  );
}
