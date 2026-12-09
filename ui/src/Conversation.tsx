// SPDX-License-Identifier: MPL-2.0
//
// A conversation (a room, a thread of it, or its pinned messages):
// messages as bubbles (own ones on the right), grouped by sender, with
// replies, reactions, pictures and files; the message box below.
// Long-pressing a message offers what Rust says can be done to it.

import {
  Clipboard,
  computed,
  effect,
  host,
  Image,
  openUrl,
  Scroll,
  signal,
  Text,
  View,
  windowSize,
  keyboardFrame,
  untracked,
  cleanup,
  lifecycle,
  type InputRef,
  type JSX,
  type ScrollEvent,
  type ScrollRef,
} from "nsh";
import { AlertDialog, Input } from "nsh/base";
import {
  act,
  checked,
  favourites,
  formats,
  formatted,
  items,
  linkPreviews,
  mentions,
  onDesktop,
  opened,
  openMedia,
  openPinned,
  pickToSend,
  pictures,
  reveal,
  room as roomOf,
  settings,
  typing,
  unsent,
  type Unsent,
  type Block,
  type Member,
  type Mark,
  type Message,
  type Poll,
  type Reaction,
  draft,
} from "./bridge";
import { ItemMenu } from "./Menu";
import { type Box, EditorBox, inputBox } from "./MessageBox";
import { Page } from "./Page";
import { clock, day } from "./format";
import { colorOf, header } from "./theme";

/** A message's key in the list: its event id, which stays; the SDK's
 * item key (`key`) only while it is being sent (no id yet). */
function keyOf(m: Message): string {
  return m.event_id || `local:${m.key}`;
}

/** A page the conversation opens above itself. */
export type Subpage =
  | { name: "forward"; event_id: string }
  // A reaction to `event_id`; without it, an emoji for the message box.
  | { name: "emoji"; event_id?: string }
  | { name: "poll" }
  | { name: "edits"; event_id: string }
  | { name: "text"; body: string };

/** An emoji picked for the message box: the box that asked takes it. */
export const toInsert = signal<string | null>(null);

/** The message boxes there are, the last made last (a thread's over its
 * room's): the desktop's shortcuts for the format menu and the emoji
 * picker are for it. */
const boxes: { format: () => void; emoji: () => void }[] = [];

/** The conversations there are, the last made last: how each goes to
 * its newest message. */
const ends: (() => void)[] = [];

/** The conversation shown to its newest message (the desktop's shortcut). */
export function toNewestMessage(): void {
  ends[ends.length - 1]?.();
}

/** The format menu or the emoji picker for the message box shown. */
export function askBox(what: "format" | "emoji"): void {
  boxes[boxes.length - 1]?.[what]();
}

/** How wide the conversation is (its pane on the desktop, the window on
 * the iPhone), for the bubbles' widths. */
const paneWidth = signal(windowSize().width);

/** A reaction given or taken back (Rust counts a given one among the
 * emoji taken most). */
function react(m: Message, key: string) {
  act("react", { event_id: m.event_id, key });
}

/** Links whose preview was asked for (Rust asks the server once too). */
const previewsAsked = new Set<string>();

function LinkCard(props: { url: string; own: boolean }) {
  if (settings()?.prefs.link_previews === false) return null;
  if (!previewsAsked.has(props.url)) {
    previewsAsked.add(props.url);
    act("preview_link", { url: props.url });
  }
  return () => {
    const preview = linkPreviews()[props.url];
    if (!preview || !(preview[0] || preview[1])) return null;
    return (
      <View
        role="button"
        onPress={() => openUrl(props.url)}
        class={`mt-1.5 border-l-2 pl-2 ${props.own ? "border-primary-foreground/60" : "border-primary"}`}
      >
        {preview[0] ? (
          <Text class={`line-clamp-2 text-[14px] font-semibold ${props.own ? "text-primary-foreground" : "text-foreground"}`}>
            {preview[0]}
          </Text>
        ) : null}
        {preview[1] ? (
          <Text class={`line-clamp-3 text-[13px] ${props.own ? "text-primary-foreground/80" : "text-muted-foreground"}`}>
            {preview[1]}
          </Text>
        ) : null}
      </View>
    );
  };
}

/** What the message box is doing besides writing a new message. */
type Mode = { reply: Message } | { edit: Message } | null;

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

/** A message's text folded after the lines the preferences say
 * (`long_messages`, 0: never), with "Show more" under it and "Show less"
 * once open. Its height is measured as laid out, at the bubble's width. */
function Folded(props: { class: string; children: JSX.Element }) {
  const open = signal(false);
  const height = signal(0);
  // Rust's, with its default; nothing is folded before the settings came.
  const limit = () => {
    const prefs = settings()?.prefs;
    return prefs ? prefs.long_messages * LINE : 0;
  };
  const tall = () => limit() > 0 && height() > limit() + LINE / 2;
  return (
    <View>
      {() => (
        <View class="overflow-hidden" style={tall() && !open() ? { maxHeight: limit() } : undefined}>
          <View class="shrink-0" onLayout={({ bounds }) => height.set(bounds.size.height)}>
            {props.children}
          </View>
        </View>
      )}
      {() =>
        tall() ? (
          <Text role="button" onPress={() => open.set(!open())} class={`pt-1 text-[13px] font-semibold ${props.class}`}>
            {open() ? "Show less" : "Show more"}
          </Text>
        ) : null
      }
    </View>
  );
}

/** The height of a line of a message's text. */
const LINE = 21;

function Centered(props: { text: string; pill?: boolean }) {
  return (
    <View class="items-center px-6 py-2">
      <View class={props.pill ? "rounded-full bg-muted px-3 py-1" : ""}>
        <Text class="text-[12px] text-muted-foreground text-center">{props.text}</Text>
      </View>
    </View>
  );
}

/** Who reacted so: "you" first, then the others in the order they did. */
function whoReacted(reaction: Reaction): string {
  return [...(reaction.mine ? ["you"] : []), ...reaction.senders].join(", ");
}

/** Every reaction of a message with who gave it. */
function showReactions(m: Message) {
  void AlertDialog.show({
    title: "Reactions",
    description: m.reactions.map((reaction) => `${reaction.key}  ${whoReacted(reaction)}`).join("\n"),
    actions: [{ id: "ok", label: "OK", role: "cancel" }],
  });
}

function Reactions(props: { message: Message; own: boolean }) {
  return (
    <View class={`flex-row flex-wrap gap-1 mt-1 ${props.own ? "justify-end" : ""}`}>
      {props.message.reactions.map((reaction) => (
        <View
          role="button"
          onPress={() => react(props.message, reaction.key)}
          onLongPress={() => showReactions(props.message)}
          accessibilityLabel={`${reaction.key} from ${whoReacted(reaction)}`}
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

/** Who read up to a message: a few names, then how many more. */
function readers(names: string[]): string {
  return names.length <= 3 ? names.join(", ") : `${names.slice(0, 3).join(", ")} +${names.length - 3}`;
}

async function confirmDelete(m: Message) {
  const answer = await AlertDialog.show({
    title: "Delete this message?",
    description: "It goes for everyone in the room.",
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "delete", label: "Delete", role: "destructive" },
    ],
  });
  if (answer.action === "delete") act("delete", { event_id: m.event_id });
}

function Bubble(props: {
  message: Message;
  first: boolean;
  picture?: string;
  marked: boolean;
  onMode: (mode: Mode) => void;
  onPage: (page: Subpage) => void;
}) {
  const m = props.message;
  const own = m.is_own;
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
      entries.push({ id: "emoji", label: "More reactions…", icon: "face.smiling" });
    }
    if (can.reply) entries.push({ id: "reply", label: "Reply", icon: "arrowshape.turn.up.left" });
    if (m.reactions.length) entries.push({ id: "reactions", label: "Who reacted", icon: "face.smiling" });
    if (can.thread) entries.push({ id: "thread", label: m.thread ? "Open thread" : "Reply in thread", icon: "bubble.left.and.bubble.right" });
    if (can.edit) entries.push({ id: "edit", label: "Edit", icon: "pencil" });
    if (can.copy) entries.push({ id: "copy", label: "Copy", icon: "doc.on.doc" });
    if (can.select) entries.push({ id: "select", label: "Select text", icon: "selection.pin.in.out" });
    if (can.copy_code) entries.push({ id: "code", label: "Copy code", icon: "chevron.left.forwardslash.chevron.right" });
    if (can.open_link) entries.push({ id: "link", label: "Open link", icon: "link" });
    if (can.history) entries.push({ id: "edits", label: "Earlier versions", icon: "clock.arrow.circlepath" });
    if (can.forward) entries.push({ id: "forward", label: "Forward…", icon: "arrowshape.turn.up.right" });
    if (can.open_media) entries.push({ id: "open", label: "Open", icon: "arrow.up.forward.square" });
    if (can.pin) entries.push({ id: "pin", label: m.pinned ? "Unpin" : "Pin", icon: m.pinned ? "pin.slash" : "pin" });
    if (can.delete) entries.push({ id: "delete", label: "Delete", icon: "trash", destructive: true });
    return entries;
  };
  const choose = ({ id }: { id: string }) => {
    if (id.startsWith("react:")) react(m, id.slice(6));
    else if (id === "emoji") props.onPage({ name: "emoji", event_id: m.event_id });
    else if (id === "forward") props.onPage({ name: "forward", event_id: m.event_id });
    else if (id === "reply") props.onMode({ reply: m });
    else if (id === "reactions") showReactions(m);
    else if (id === "edit") props.onMode({ edit: m });
    else if (id === "thread") act("open_thread", { event_id: m.event_id });
    else if (id === "copy") void Clipboard.writeText(m.copy);
    else if (id === "select") props.onPage({ name: "text", body: m.copy });
    else if (id === "code") void Clipboard.writeText(m.code);
    else if (id === "link") {
      // The address Rust says "open link" opens (a mail address too).
      if (m.link) openUrl(m.link);
    } else if (id === "edits") props.onPage({ name: "edits", event_id: m.event_id });
    else if (id === "open") openMedia(m.event_id);
    else if (id === "pin") act("toggle_pin", { event_id: m.event_id });
    else if (id === "delete") void confirmDelete(m);
  };
  const bubbleClass = own
    ? "bg-primary rounded-[20px] rounded-br-md"
    : "bg-card rounded-[20px] rounded-bl-md border border-border";
  const textClass = own ? "text-primary-foreground" : "text-foreground";
  const faint = own ? "text-primary-foreground/70" : "text-muted-foreground";
  const width = Math.round(Math.min(paneWidth(), 900) * 0.78);
  const picture = m.image && props.picture;
  return (
    <View class={`px-3 ${props.first ? "pt-2.5" : "pt-0.5"} ${own ? "items-end" : "items-start"}`}>
      {!own && props.first ? (
        <Text class="text-[12px] font-semibold ml-3 mb-0.5" style={{ color: m.sender_color || colorOf(m.sender_name) }}>
          {m.sender_name}
        </Text>
      ) : null}
      <ItemMenu
        items={menu()}
        onSelect={choose}
        trigger={
          picture ? (
            // A picture fills its bubble; a tap shows it whole.
            <View
              role="button"
              onPress={() => openMedia(m.event_id)}
              class={`overflow-hidden ${own ? "rounded-[20px] rounded-br-md" : "rounded-[20px] rounded-bl-md"} ${bubbleClass}`}
              style={{ width: Math.min(width, 260) }}
            >
              <Image src={picture} style={{ width: Math.min(width, 260), height: 260, objectFit: "cover" }} />
              {m.caption ? (
                <Text class={`px-3.5 pt-2 text-[16px] ${textClass}`}>{m.caption}</Text>
              ) : null}
              <Text class={`px-3.5 pb-1.5 pt-1 text-[11px] text-right ${faint}`}>{clock(m.ts_ms)}</Text>
            </View>
          ) : (
            <View
              class={`px-3.5 py-2 ${bubbleClass} ${m.pending ? "opacity-60" : ""} ${props.marked ? "border-2 border-primary" : ""}`}
              style={{ maxWidth: width }}
            >
              {m.reply ? (
                <View
                  role="button"
                  onPress={() => m.reply_to && act("reveal", { event_id: m.reply_to })}
                  class={`border-l-2 pl-2 mb-1 ${own ? "border-primary-foreground/60" : "border-primary"}`}
                >
                  <Text class={`line-clamp-1 text-[12px] font-semibold ${own ? "text-primary-foreground" : "text-primary"}`}>
                    {m.reply[0]}
                  </Text>
                  <Text class={`line-clamp-2 text-[13px] ${faint}`}>{m.reply[1]}</Text>
                </View>
              ) : null}
              <Folded class={own ? "text-primary-foreground/80" : "text-primary"}>{m.kind === "Media" ? (
                <View role="button" onPress={() => openMedia(m.event_id)} class="flex-row items-center gap-2.5">
                  <View class={`w-10 h-10 rounded-xl items-center justify-center ${own ? "bg-black/15" : "bg-muted"}`}>
                    <Text class="text-[18px]">{m.image ? "🖼" : m.voice ? "🎤" : "📄"}</Text>
                  </View>
                  <View class="shrink">
                    <Text class={`line-clamp-2 text-[15px] font-medium ${textClass}`}>{m.body}</Text>
                    <Text class={`text-[12px] ${faint}`}>{m.image ? "loading picture…" : "tap to open"}</Text>
                  </View>
                </View>
              ) : m.kind === "Emote" ? (
                <Text class={`text-[16px] italic ${textClass}`}>* {m.sender_name} {m.body}</Text>
              ) : m.blocks.length ? (
                <Blocks blocks={m.blocks} own={own} />
              ) : (
                <Text class={`text-[16px] leading-[21px] ${textClass}`}>{m.body}</Text>
              )}</Folded>
              {m.preview_link ? <LinkCard url={m.preview_link} own={own} /> : null}
              <View class="flex-row justify-end items-center gap-1 mt-0.5">
                {m.pinned ? <Text class={`text-[11px] ${faint}`}>📌</Text> : null}
                {m.warning ? <Text class="text-[11px] text-destructive">⚠ {m.warning}</Text> : null}
                {m.edited ? <Text class={`text-[11px] ${faint}`}>edited</Text> : null}
                <Text class={`text-[11px] ${m.failed ? "text-destructive" : faint}`}>
                  {m.failed ? "not sent" : m.pending ? "sending…" : clock(m.ts_ms)}
                </Text>
              </View>
            </View>
          )
        }
      />
      {m.reactions.length ? <Reactions message={m} own={own} /> : null}
      {m.read_by.length && settings()?.prefs.read_receipts !== false ? (
        <Text class={`mt-0.5 mx-3 text-[11px] text-muted-foreground line-clamp-1 ${own ? "text-right" : ""}`}>
          {settings()?.prefs.read_receipts_count
            ? `✓ read by ${m.read_by.length} ${m.read_by.length === 1 ? "person" : "people"}`
            : `✓ read by ${readers(m.read_by)}`}
        </Text>
      ) : null}
      {m.thread ? (
        <View role="button" onPress={() => act("open_thread", { event_id: m.event_id })} class="mt-1 mx-3 flex-row gap-1">
          <Text class="text-[13px] font-semibold text-primary">
            {m.thread[0]} {m.thread[0] === 1 ? "reply" : "replies"}
          </Text>
          {m.thread[1] ? (
            <Text class="line-clamp-1 shrink text-[13px] text-muted-foreground">
              · {m.thread[1][0]}: {m.thread[1][1]}
            </Text>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}

function PollCard(props: { message: Message }) {
  const poll = (props.message.kind as { Poll: Poll }).Poll;
  const total = Math.max(1, poll.voter_count);
  const shown = poll.results_visible || poll.is_ended;
  const end = async () => {
    const answer = await AlertDialog.show({
      title: "End this poll?",
      description: "Nobody can vote any more, and everyone sees the results.",
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "end", label: "End poll", role: "destructive" },
      ],
    });
    if (answer.action === "end") act("end_poll", { event_id: props.message.event_id });
  };
  return (
    <View class="px-3 pt-2.5 items-start">
      <View class="w-[85%] rounded-[20px] bg-card border border-border p-3.5 gap-2">
        <Text class="text-[12px] font-semibold" style={{ color: props.message.sender_color }}>
          {props.message.sender_name} ·{" "}
          {poll.is_ended ? "poll ended" : poll.max_selections > 1 ? "poll, several answers" : "poll"}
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
              <View class="flex-row items-center justify-between gap-2 px-3 py-2.5">
                <View class="shrink">
                  <Text class={`text-[16px] text-foreground ${answer.is_winner && poll.is_ended ? "font-semibold" : ""}`}>
                    {answer.self_voted ? "✓ " : ""}
                    {answer.text}
                  </Text>
                  {/* Who voted for it, as far as the room may see. */}
                  {(shown || answer.voters.length) && answer.voters.length ? (
                    <Text class="text-[12px] text-muted-foreground line-clamp-2">{answer.voters.join(", ")}</Text>
                  ) : null}
                </View>
                {shown ? <Text class="text-[14px] text-muted-foreground">{answer.voters.length}</Text> : null}
              </View>
            </View>
          );
        })}
        <View class="flex-row justify-between items-center">
          <Text class="text-[12px] text-muted-foreground">
            {poll.voter_count} {poll.voter_count === 1 ? "vote" : "votes"}
            {shown ? "" : " · results when it ends"}
          </Text>
          {props.message.can.end_poll && !poll.is_ended ? (
            <View role="button" onPress={end}>
              <Text class="text-[13px] font-semibold text-primary">End poll</Text>
            </View>
          ) : null}
        </View>
      </View>
    </View>
  );
}

function Row(props: {
  message: Message;
  first: boolean;
  picture?: string;
  marked: boolean;
  onMode: (mode: Mode) => void;
  onPage: (page: Subpage) => void;
}) {
  const m = props.message;
  if (typeof m.kind === "object") return <PollCard message={m} />;
  switch (m.kind) {
    case "DateDivider":
      return <Centered text={m.body || day(m.ts_ms)} pill />;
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
      return (
        <Bubble
          message={m}
          first={props.first}
          picture={props.picture}
          marked={props.marked}
          onMode={props.onMode}
          onPage={props.onPage}
        />
      );
  }
}

/** Recording a voice message: how long so far (the Swift host records). */
function VoiceBar(props: { onDone: () => void }) {
  const started = Date.now();
  const seconds = signal(0);
  const timer = setInterval(() => seconds.set(Math.floor((Date.now() - started) / 1000)), 250);
  const end = (send: boolean) => {
    clearInterval(timer);
    void host.call(send ? "voiceSend" : "voiceCancel").catch(() => {});
    props.onDone();
  };
  return (
    <View class="flex-row items-center gap-3 px-4 py-3">
      <View class="w-3 h-3 rounded-full bg-destructive" />
      <Text class="flex-1 text-[16px] text-foreground">
        {() => `${Math.floor(seconds() / 60)}:${String(seconds() % 60).padStart(2, "0")}`}
      </Text>
      <View role="button" onPress={() => end(false)} class="px-3 py-2">
        <Text class="text-[16px] text-muted-foreground">Cancel</Text>
      </View>
      <View role="button" onPress={() => end(true)} class="px-4 py-2 rounded-full bg-primary">
        <Text class="text-[16px] font-semibold text-primary-foreground">Send</Text>
      </View>
    </View>
  );
}

function Composer(props: {
  room: string;
  thread: string | null;
  mode: () => Mode;
  done: () => void;
  sent: () => void;
  onPage: (page: Subpage) => void;
}) {
  // The box keeps its own text (a round trip per key would lose keys);
  // this follows it, and the ref empties or fills it.
  const text = signal("");
  // What iOS still holds as marked text (the last words typed, before it
  // commits them): shown in the box, not yet in its value.
  const composing = signal("");
  let box: Box | undefined;
  // Read untracked: an effect that fills the box must not run again at
  // every key typed into it.
  const replaceText = (value: string) => {
    box?.select(0, untracked(text).length + untracked(composing).length);
    box?.insert(value);
  };
  // A text the box is given whole (a format's result); the box keeps its
  // own text otherwise. It takes a value only when it differs from the
  // one given before, so the same text again goes through what it holds
  // now (typed since).
  const given = signal<string | undefined>(undefined);
  const give = (value: string) => {
    // The desktop's editor takes it at once.
    if (onDesktop()) {
      box?.setText(value);
      text.set(value);
      return;
    }
    if (untracked(given) === value) {
      given.set(untracked(text) + untracked(composing));
      setTimeout(() => given.set(value), 0);
    } else {
      given.set(value);
    }
    text.set(value);
  };
  const height = signal(36);
  // What is selected in the box (UTF-16 units), for a format.
  let selection = { start: 0, end: 0 };
  // This box asked for a format, or for an emoji from the picker: the
  // answer is its own (the chat's box stays under a thread's).
  let askedFormat = false;
  let askedEmoji = false;
  effect(() => {
    const done = formatted();
    if (!done || !askedFormat) return;
    askedFormat = false;
    untracked(() => {
      // Focused first: the format sheet took the focus, and an input
      // without it selects nothing (the text would go in after it).
      box?.focus();
      give(done.text);
      setTimeout(() => box?.select(done.start, done.end), 80);
    });
  });
  effect(() => {
    const emoji = toInsert();
    if (!emoji || !askedEmoji) return;
    askedEmoji = false;
    untracked(() => {
      toInsert.set(null);
      box?.focus();
      box?.select(selection.start, selection.end);
      box?.insert(emoji);
      act("used_emoji", { emoji });
    });
  });
  // What is marked in the text (misspelled words, LanguageTool's
  // findings): asked once typing pauses (the 700 ms of Rust's
  // `checking::PAUSE`). Rust decides what checks it (the desktop's
  // dictionaries, a LanguageTool server; the iPhone spells by itself) and
  // answers with what is marked (no marks where nothing checks).
  let checkTimer: ReturnType<typeof setTimeout> | undefined;
  const askCheck = () => {
    if (checkTimer) clearTimeout(checkTimer);
    checkTimer = setTimeout(() => {
      const now = untracked(text) + untracked(composing);
      act("check", { text: now });
    }, 700);
  };
  // Only what is marked in the text as it is now.
  const marks = computed(() => {
    const told = checked();
    return told && told.text === text() + composing() ? told.marks : [];
  });
  // For the bar: the one at the caret first (a click into an underlined
  // word brings its corrections to the front).
  const caret = signal(0);
  const offered = computed(() => {
    const at = caret();
    const all = marks();
    const here = all.findIndex((mark) => mark.start <= at && at <= mark.end);
    return here <= 0 ? all : [all[here], ...all.slice(0, here), ...all.slice(here + 1)];
  });
  const correct = (mark: Mark, word: string) => {
    const now = untracked(text) + untracked(composing);
    const fixed = now.slice(0, mark.start) + word + now.slice(mark.end);
    box?.focus();
    give(fixed);
    const caret = mark.start + word.length;
    setTimeout(() => box?.select(caret, caret), 80);
    askCheck();
  };
  const format = async () => {
    const answer = await AlertDialog.show({
      title: "Format",
      description: "What is selected, or the word or line at the cursor.",
      presentation: "actionSheet",
      actions: [
        ...formats().map((entry) => ({ id: entry.format, label: `${entry.label}   ${entry.example}` })),
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    if (!answer.action || answer.action === "cancel") return;
    askedFormat = true;
    act("format", { text: untracked(text) + untracked(composing), start: selection.start, end: selection.end, format: answer.action });
  };
  // The shortcuts' way to this box while it is there.
  const asks = {
    format: () => void format(),
    emoji: () => {
      askedEmoji = true;
      props.onPage({ name: "emoji" });
    },
  };
  boxes.push(asks);
  cleanup(() => {
    const at = boxes.indexOf(asks);
    if (at >= 0) boxes.splice(at, 1);
  });
  // Who was completed with @: sent as mentioned while their name stays.
  let mentioned: Member[] = [];
  const recording = signal(false);
  // Who the @-word at the caret is for is Rust's to say (as in the
  // terminal: at the caret, others than oneself, who start with it
  // first): asked at each change of the text or the caret, shown only for
  // the text and caret it was answered for.
  effect(() => {
    const now = text();
    const at = Math.min(caret(), now.length);
    untracked(() => act("mention", { text: now, cursor: at }));
  });
  const suggestions = computed(() => {
    const told = mentions();
    const now = text();
    return told && told.text === now && told.cursor === Math.min(caret(), now.length) ? told.members : [];
  });
  const mention = (member: Member) => {
    const told = untracked(mentions);
    if (!told) return;
    // Only the "@…" Rust found at the caret is replaced (as a spelling
    // correction is): the caret goes after the name.
    const inserted = `@${member.name} `;
    const now = told.text;
    // The list's press took the focus: back to the box first.
    box?.focus();
    give(now.slice(0, told.start) + inserted + now.slice(told.cursor));
    const after = told.start + inserted.length;
    setTimeout(() => box?.select(after, after), 80);
    if (!mentioned.some((m) => m.user_id === member.user_id)) mentioned.push(member);
  };
  // Others are told when writing starts and stops, not at every key.
  let writing = false;
  const tellWriting = (now: boolean) => {
    if (now !== writing) {
      writing = now;
      act("typing", { active: now });
    }
  };
  // A message Rust gave back unsent comes back into the box it was
  // written in (this room's, this thread's), after what was typed since:
  // those words are not lost for it. An edit that was refused comes back
  // the same way, as a text to send.
  const takeBack = () => {
    const mine = (back: Unsent) => back.room === props.room && back.thread === props.thread;
    const all = untracked(unsent);
    if (!all.some(mine)) return;
    // The box is not there yet (the page is just being made): a moment later.
    if (!box) return void setTimeout(takeBack, 100);
    const typed = untracked(text) + untracked(composing);
    const texts = all.filter(mine).map((back) => back.text);
    const end = typed.length;
    box.select(end, end);
    box.insert((typed ? "\n" : "") + texts.join("\n"));
    unsent.set(all.filter((back) => !mine(back)));
  };
  effect(() => {
    unsent();
    takeBack();
  });
  // What is written here and not sent (not a message being edited) is
  // this conversation's draft, which Rust keeps: the box starts with what
  // Rust told of it, and tells Rust its text once typing pauses, and at
  // once when the box goes away or the app leaves the front (iOS may end
  // it in the background without a word).
  const editing = () => {
    const mode = untracked(props.mode);
    return !!mode && "edit" in mode;
  };
  // The draft as this box has it, and as Rust was told it last.
  let kept = "";
  let told = "";
  let pause: ReturnType<typeof setTimeout> | undefined;
  const tell = () => {
    if (pause) clearTimeout(pause);
    pause = undefined;
    if (kept === told) return;
    told = kept;
    act("draft", { text: kept }, { room: props.room, thread: props.thread });
  };
  const remember = (value: string) => {
    if (editing()) return;
    kept = value + untracked(composing);
    if (pause) clearTimeout(pause);
    if (kept) pause = setTimeout(tell, 500);
    else tell();
  };
  cleanup(tell);
  effect(() => {
    if (lifecycle() !== "active") untracked(tell);
  });
  // The desktop's editor is there a moment after the box.
  const fill = (value: string, tries = 20) => {
    if (onDesktop() && !box) {
      if (tries > 0) setTimeout(() => fill(value, tries - 1), 50);
      return;
    }
    give(value);
  };
  // A draft back in the box: the box has the focus (on the iPhone, the
  // keyboard comes up), to go on writing it.
  const focusSoon = (tries = 20) => {
    if (!box) {
      if (tries > 0) setTimeout(() => focusSoon(tries - 1), 50);
      return;
    }
    setTimeout(() => box?.focus(), 150);
  };
  // Rust tells the draft with the conversation (`opened`): when this box
  // is made, or later where it was made first (a thread opened at once
  // over its room). An empty box takes it; one written in keeps its own.
  effect(() => {
    const said = draft();
    untracked(() => {
      if (said.room !== props.room || said.thread !== props.thread || !said.text) return;
      if (editing() || text() + composing() !== "") return;
      take(said.text);
    });
  });
  function take(value: string) {
    kept = told = value;
    fill(value);
    focusSoon();
  }
  // Editing starts with the message's words in the box (once, as the
  // mode changes); after it, the draft is back.
  let wasEditing = false;
  effect(() => {
    const mode = props.mode();
    untracked(() => {
    if (mode && "edit" in mode) {
      wasEditing = true;
      replaceText(mode.edit.body);
      box?.focus();
    } else {
      if (wasEditing) {
        wasEditing = false;
        fill(kept);
      }
      if (mode && "reply" in mode) box?.focus();
    }
    });
  });
  // Marked text is committed first (moving the caret does), so that the
  // words still held go out too.
  const send = () => {
    const held = composing();
    if (held) {
      const end = text().length + held.length;
      box?.select(end, end);
      setTimeout(sendNow, 80);
    } else {
      sendNow();
    }
  };
  const sendNow = () => {
    const body = (text() + composing()).trim();
    if (!body) return;
    const mode = props.mode();
    const mentions = mentioned;
    mentioned = [];
    if (mode && "reply" in mode) act("reply", { event_id: mode.reply.event_id, text: body, mentions });
    else if (mode && "edit" in mode) act("edit", { event_id: mode.edit.event_id, text: body, mentions });
    else act("send", { text: body, mentions });
    // Sent: no draft (an edit leaves the draft as it was).
    if (!(mode && "edit" in mode)) {
      kept = "";
      tell();
    }
    replaceText("");
    text.set("");
    composing.set("");
    props.done();
    props.sent();
    tellWriting(false);
  };
  const attach = async () => {
    const answer = await AlertDialog.show({
      presentation: "actionSheet",
      // No camera or voice messages on the desktop (yet).
      actions: [
        { id: "photo", label: "Photo or video" },
        ...(onDesktop()
          ? []
          : [
              { id: "camera", label: "Take a photo" },
              { id: "voice", label: "Voice message" },
            ]),
        { id: "file", label: "File" },
        { id: "poll", label: "Poll" },
        { id: "emoji", label: "Emoji" },
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    if (answer.action === "photo") pickToSend("photo");
    if (answer.action === "camera") void host.call("camera").catch(() => {});
    if (answer.action === "file") pickToSend("file");
    if (answer.action === "poll") props.onPage({ name: "poll" });
    if (answer.action === "emoji") {
      askedEmoji = true;
      props.onPage({ name: "emoji" });
    }
    if (answer.action === "voice") {
      // The host answers once the microphone records (or says why not).
      const started = await host.call<boolean>("voiceStart").catch(() => false);
      if (started) recording.set(true);
    }
  };
  return (
    <View class="border-t border-border bg-background pb-[env(safe-area-inset-bottom)]">
      {() =>
        suggestions().length ? (
          <View class="px-3 pt-2 gap-1">
            {suggestions().map((member) => (
              <View role="button" onPress={() => mention(member)} class="flex-row items-center gap-2 px-2 py-1.5 rounded-lg active:bg-accent">
                <Text class="text-[15px] font-semibold text-foreground">{member.name}</Text>
                <Text class="flex-1 text-[13px] text-muted-foreground line-clamp-1">{member.user_id}</Text>
              </View>
            ))}
          </View>
        ) : null
      }
      {() => {
        const mode = props.mode();
        if (!mode) return null;
        const editing = "edit" in mode;
        const message = editing ? mode.edit : mode.reply;
        return (
          <View class="flex-row items-center gap-2 px-4 pt-2">
            <View class="flex-1 border-l-2 border-primary pl-2">
              <Text class="text-[12px] font-semibold text-primary">
                {editing ? "Edit message" : `Reply to ${message.sender_name}`}
              </Text>
              <Text class="line-clamp-1 text-[13px] text-muted-foreground">{message.body}</Text>
            </View>
            <View
              role="button"
              onPress={() => {
                if (editing) replaceText("");
                props.done();
              }}
              class="p-2"
            >
              <Text class="text-muted-foreground">✕</Text>
            </View>
          </View>
        );
      }}
      {() =>
        marks().length ? (
          <Scroll horizontal class="max-h-[44px]" contentClass="flex-row items-center gap-2 px-3 pt-2">
            {offered()
              .slice(0, 6)
              .map((mark) => (
                <View class="flex-row items-center gap-1 rounded-full border border-border bg-card pl-3 pr-1 py-0.5">
                  <Text
                    class={`text-[14px] line-through ${mark.spelling ? "text-destructive" : "text-muted-foreground"}`}
                    tooltip={mark.message ?? undefined}
                  >
                    {mark.word}
                  </Text>
                  {mark.suggestions.slice(0, 3).map((word) => (
                    <View role="button" onPress={() => correct(mark, word)} class="rounded-full px-2 py-1 active:bg-accent hover:bg-accent">
                      <Text class="text-[14px] font-semibold text-primary">{word}</Text>
                    </View>
                  ))}
                  {mark.spelling ? (
                    <View
                      role="button"
                      accessibilityLabel={`Ignore ${mark.word}`}
                      onPress={() => act("ignore_word", { word: mark.word })}
                      class="rounded-full px-2 py-1 active:bg-accent hover:bg-accent"
                    >
                      <Text class="text-[13px] text-muted-foreground">Ignore</Text>
                    </View>
                  ) : mark.message ? (
                    <Text class="max-w-[260px] px-1 text-[12px] text-muted-foreground line-clamp-1">{mark.message}</Text>
                  ) : null}
                </View>
              ))}
          </Scroll>
        ) : null
      }
      {() => (recording() ? <VoiceBar onDone={() => recording.set(false)} /> : null)}
      <View class="flex-row items-end gap-2 px-3 py-2">
        <View role="button" onPress={attach} class="w-9 h-9 rounded-full items-center justify-center bg-muted">
          <Text class="text-[22px] leading-[24px] text-foreground">+</Text>
        </View>
        <View role="button" accessibilityLabel="Format" onPress={() => void format()} class="w-9 h-9 rounded-full items-center justify-center bg-muted">
          <Text class="text-[15px] font-semibold text-foreground">Aa</Text>
        </View>
        {onDesktop() ? (
          <EditorBox
            marks={marks}
            placeholder="Message"
            onBox={(made) => (box = made)}
            onChange={(value) => {
              text.set(value);
              tellWriting(value.length > 0);
              askCheck();
              remember(value);
            }}
            onSelection={(at) => {
              selection = at;
              caret.set(at.end);
            }}
            onSubmit={() => send()}
            class="flex-1 rounded-[18px] border border-border bg-card px-2.5 py-1.5"
          />
        ) : (
          <Input
            ref={(ref: InputRef) => (box = inputBox(ref))}
            testID="composer"
            value={given()}
            multiline
            placeholder="Message"
            // On the desktop Enter sends (Shift+Enter: a new line); on the
            // iPhone return is a new line, the button sends.
            submitBehavior={onDesktop() ? "submit" : "newline"}
            onSubmit={() => send()}
            onChange={({ value }: { value: string }) => {
              text.set(value);
              tellWriting(value.length > 0);
              askCheck();
              remember(value);
            }}
            autoCorrect={settings()?.prefs.spellcheck !== false}
            onSelectionChange={(at: { start: number; end: number }) => {
              selection = at;
              caret.set(at.end);
            }}
            onCompositionChange={({ composing: now, text: held }: { composing: boolean; text: string }) =>
              composing.set(now ? held : "")
            }
            onContentSizeChange={({ size }: { size: { height: number } }) =>
              height.set(Math.min(120, Math.max(36, size.height + 16)))
            }
            class="flex-1 rounded-[18px] border border-border bg-card px-3.5 py-2 text-[16px] text-foreground"
            style={{ height: height() }}
          />
        )}
        <View
          role="button"
          onPress={send}
          class={`w-9 h-9 rounded-full items-center justify-center ${text().trim() ? "bg-primary" : "bg-muted"}`}
        >
          <Text class={`text-[18px] font-bold ${text().trim() ? "text-primary-foreground" : "text-muted-foreground"}`}>
            {props.mode() && "edit" in props.mode()! ? "✓" : "↑"}
          </Text>
        </View>
      </View>
    </View>
  );
}

export function Conversation(props: {
  room: string;
  thread?: string | null;
  onInfo?: () => void;
  onPage: (page: Subpage) => void;
}) {
  const mode = signal<Mode>(null);
  // Rust says whether the thread shown is the pinned messages (this
  // page is made once it is open).
  const pinnedView = !!props.thread && openPinned();
  const title = () =>
    props.thread ? (pinnedView ? "Pinned" : "Thread") : roomOf(props.room)?.name ?? "";
  const subtitle = () => {
    const names = typing();
    return names.length ? `${names.join(", ")} ${names.length === 1 ? "is" : "are"} writing…` : "";
  };
  // In reading order, with the pictures that came. nsh 0.8 redraws a
  // row only for a new item object: a message whose picture came is a
  // copy with it.
  const shown = computed(() => {
    const got = pictures();
    return items().map((m) => (m.image && got[m.event_id] ? { ...m, picture: got[m.event_id] } : m));
  });
  // The messages that start a group (their sender's name above them).
  const firsts = computed(() => {
    const list = items();
    return new Set(list.filter((m) => !m.continues).map(keyOf));
  });
  // At the end, the view stays at the end as messages come.
  let scroller: ScrollRef | undefined;
  // Read untracked: following it must not run the effects below again
  // at every scroll.
  const atEnd = signal(true);
  const isAtEnd = () => untracked(atEnd);
  const toEnd = (animated: boolean) => setTimeout(() => scroller?.scrollToEnd({ animated }), 60);
  // To the newest message: the ↓ button, and the desktop's shortcut for
  // the conversation shown last.
  const toNewest = () => {
    atEnd.set(true);
    toEnd(true);
  };
  ends.push(toNewest);
  cleanup(() => {
    const at = ends.indexOf(toNewest);
    if (at >= 0) ends.splice(at, 1);
  });
  effect(() => {
    shown();
    if (isAtEnd()) toEnd(true);
  });
  // The keyboard coming or going changes what fits: the end stays in view.
  effect(() => {
    keyboardFrame();
    if (isAtEnd()) toEnd(false);
  });
  // A conversation Rust opened anew (back from a thread) starts at its
  // newest message, once its messages are there.
  let shownFor = -1;
  effect(() => {
    const count = opened();
    if (count !== shownFor && items().length) {
      shownFor = count;
      // Not when a message is to be shown instead (a search hit).
      if (untracked(reveal)) return;
      atEnd.set(true);
      setTimeout(() => scroller?.scrollToEnd({ animated: false }), 50);
      // Again once the rows settled (pictures, polls: the desktop lays
      // them out later).
      setTimeout(() => isAtEnd() && scroller?.scrollToEnd({ animated: false }), 500);
    }
  });
  // Where each message is in the scroll view (its rows' layout), to jump to.
  const rowTop = new Map<string, number>();
  // A message asked for (a search hit, a reply's original): scrolled to and
  // marked for a moment, once it is laid out (it may come with older ones).
  effect(() => {
    const id = reveal();
    if (!id) return;
    atEnd.set(false);
    let tries = 0;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const jump = () => {
      const top = rowTop.get(id);
      if (top !== undefined) {
        // Once more after the rows settled (pictures, older messages).
        scroller?.scrollTo({ y: Math.max(0, top - 120), animated: true });
        timer = setTimeout(() => {
          const settled = rowTop.get(id);
          if (settled !== undefined) scroller?.scrollTo({ y: Math.max(0, settled - 120), animated: true });
          timer = setTimeout(() => reveal.set(null), 2000);
        }, 400);
      } else if (tries++ < 20) {
        timer = setTimeout(jump, 200);
      } else {
        reveal.set(null);
      }
    };
    timer = setTimeout(jump, 150);
    return () => timer && clearTimeout(timer);
  });
  return (
    <Page
      headerStyle={header()}
      title={title()}
      headerBackTitle=""
      ios={props.onInfo ? { headerRightSymbol: "info.circle" } : undefined}
      headerRight={
        props.onInfo ? (
          <View role="button" onPress={props.onInfo}>
            <Text class="text-primary">Info</Text>
          </View>
        ) : undefined
      }
    >
      <View
        class="flex-1 bg-background pb-[env(keyboard-inset-height)]"
        onLayout={({ bounds }) => paneWidth.set(bounds.size.width)}
      >
        {/* All messages in a plain scroll view, in reading order: nsh 0.8's
            recycling List showed reused cells with old messages (wrong order,
            missing ones) once older messages came in. A conversation holds a
            few hundred at most. Dragging down at the top loads older ones. */}
        <View class="flex-1">
          <Scroll
            ref={(ref: ScrollRef) => (scroller = ref)}
            class="flex-1"
            contentClass="pb-2 grow justify-end"
            keyboardDismissMode="interactive"
            scrollEventThrottle={100}
            onScroll={(e: ScrollEvent) => {
              const now = e.offset.y + e.size.height >= e.contentSize.height - 120;
              if (now !== isAtEnd()) atEnd.set(now);
            }}
            onScrollDragEnd={(e: { offset: { y: number } }) => {
              // Dragged at the very top: the messages before these.
              if (e.offset.y < 40) act("load_older");
            }}
          >
            {() =>
              shown().length === 0 ? (
                <View class="items-center p-10">
                  <Text class="text-muted-foreground">{pinnedView ? "Nothing pinned." : ""}</Text>
                </View>
              ) : (
                shown().map((m) => (
                  <View onLayout={({ bounds }) => m.event_id && rowTop.set(m.event_id, bounds.origin.y)}>
                    <Row
                      message={m}
                      first={firsts().has(keyOf(m))}
                      picture={m.picture}
                      marked={reveal() === m.event_id}
                      onMode={(next) => mode.set(next)}
                      onPage={props.onPage}
                    />
                  </View>
                ))
              )
            }
          </Scroll>
          {() =>
            atEnd() ? null : (
              <View
                role="button"
                accessibilityLabel="To the newest message"
                tooltip="To the newest message"
                onPress={toNewest}
                class="absolute right-3 bottom-3 w-10 h-10 rounded-full items-center justify-center bg-card border border-border shadow-md"
              >
                <Text class="text-[18px] font-bold text-foreground">↓</Text>
              </View>
            )
          }
        </View>
        {() => (subtitle() ? <Text class="px-4 pb-1 text-[12px] text-muted-foreground">{subtitle()}</Text> : null)}
        {pinnedView ? null : (
          <Composer
            room={props.room}
            thread={props.thread ?? null}
            mode={mode}
            onPage={props.onPage}
            done={() => mode.set(null)}
            sent={toNewest}
          />
        )}
      </View>
    </Page>
  );
}
