// SPDX-License-Identifier: MPL-2.0
//
// A conversation (a room, a thread of it, or its pinned messages):
// messages as bubbles (own ones on the right), grouped by sender, with
// replies, reactions, pictures and files; the message box below.
// Long-pressing a message (a right click on the desktop) offers what Rust
// says can be done to it. What each row holds is `rows.ts`'s; this lays
// it out.

import {
  Clipboard,
  computed,
  effect,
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
  type JSX,
  type ScrollEvent,
  type ScrollRef,
} from "nsh";
import { AlertDialog } from "nsh/base";
import {
  act,
  apply,
  ask as askRust,
  askPreview,
  favourites,
  items,
  linkPreviews,
  onDesktop,
  opened,
  openMedia,
  openPinned,
  openRoom,
  openThread,
  pictures,
  reveal,
  room as roomOf,
  settings,
  typing,
  type Block,
  type Message,
  type Poll,
  type Reaction,
} from "./bridge";
import { Composer, type Mode } from "./composer";
import { MessageMenu } from "./Menu";
import { chosen, endPoll, rowOf, type Badges, type Does, type Question, type Row } from "./rows";
import { MessageBox } from "./MessageBox";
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
  // A reaction to `event_id`; without it, an emoji for the message box
  // that asked (`asked`, its question's number, which the pick answers).
  | { name: "emoji"; event_id?: string; asked?: number }
  | { name: "poll" }
  | { name: "edits"; event_id: string }
  | { name: "text"; body: string };

/** How each conversation there is goes to its newest message, by its
 * room and thread. */
const ends = new Map<string, () => void>();
const endKey = (room: string | null, thread: string | null) => `${room ?? ""}\n${thread ?? ""}`;

/** The conversation shown to its newest message (the desktop's shortcut). */
export function toNewestMessage(): void {
  ends.get(endKey(openRoom(), openThread()))?.();
}

/** How wide the conversation is (its pane on the desktop, the window on
 * the iPhone), for the bubbles' widths. */
const paneWidth = signal(windowSize().width);

/** A reaction given or taken back (Rust counts a given one among the
 * emoji taken most). */
function react(m: Message, key: string) {
  act("react", { event_id: m.event_id, key });
}

/** A link's preview; Rust sends `preview_link` only where previews are
 * wanted. */
function LinkCard(props: { url: string; own: boolean }) {
  askPreview(props.url);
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

/** What a row's entry or button does, carried out. */
function carry(does: Does, m: Message, props: { onMode: (mode: Mode) => void; onPage: (page: Subpage) => void }) {
  switch (does.type) {
    case "react":
      return react(m, does.key);
    case "page":
      return props.onPage(does.page);
    case "mode":
      return props.onMode(does.mode);
    case "act":
      return act(does.action, does.fields);
    case "copy":
      return void Clipboard.writeText(does.text);
    case "open_url":
      return openUrl(does.url);
    case "open_media":
      return openMedia(does.event_id);
    case "who_reacted":
      return showReactions(m);
    case "ask":
      return void ask(does.question, m, props);
  }
}

async function ask(question: Question, m: Message, props: { onMode: (mode: Mode) => void; onPage: (page: Subpage) => void }) {
  const answer = await AlertDialog.show({
    title: question.title,
    description: question.description,
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "yes", label: question.yes, role: "destructive" },
    ],
  });
  if (answer.action === "yes") carry(question.then, m, props);
}

/** What is shown beside a message's time: pinned, a warning, edited. */
function BadgeLine(props: { badges: Badges; faint: string; class?: string }) {
  const b = props.badges;
  return (
    <View class={`flex-row flex-wrap justify-end items-center gap-1 ${props.class ?? ""}`}>
      {b.pinned ? <Text class={`text-[11px] ${props.faint}`}>📌</Text> : null}
      {b.warning ? <Text class="text-[11px] text-destructive">{`⚠ ${b.warning}`}</Text> : null}
      {b.edited ? <Text class={`text-[11px] ${props.faint}`}>edited</Text> : null}
      <Text class={`text-[11px] ${b.failed ? "text-destructive" : props.faint}`}>{b.status}</Text>
    </View>
  );
}

/** A bubble of words or a file. */
function Bubble(props: { message: Message; row: Row; marked: boolean }) {
  const m = props.message;
  const own = m.is_own;
  const textClass = own ? "text-primary-foreground" : "text-foreground";
  const faint = own ? "text-primary-foreground/70" : "text-muted-foreground";
  return (
    <View
      class={`px-3.5 py-2 ${bubbleClass(own)} ${m.pending ? "opacity-60" : ""} ${props.marked ? "border-2 border-primary" : ""}`}
      style={{ maxWidth: bubbleWidth() }}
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
      <BadgeLine badges={props.row.badges} faint={faint} class="mt-0.5" />
    </View>
  );
}

const bubbleClass = (own: boolean) =>
  own ? "bg-primary rounded-[20px] rounded-br-md" : "bg-card rounded-[20px] rounded-bl-md border border-border";

/** How wide a bubble may be. */
const bubbleWidth = () => Math.round(Math.min(paneWidth(), 900) * 0.78);

/** A picture filling its bubble; a tap shows it whole. */
function Picture(props: { message: Message; row: Row; src: string; marked: boolean }) {
  const m = props.message;
  const own = m.is_own;
  const width = Math.min(bubbleWidth(), 260);
  const faint = own ? "text-primary-foreground/70" : "text-muted-foreground";
  return (
    <View
      role="button"
      onPress={() => openMedia(m.event_id)}
      class={`overflow-hidden ${bubbleClass(own)} ${props.marked ? "border-2 border-primary" : ""}`}
      style={{ width }}
    >
      <Image src={props.src} style={{ width, height: 260, objectFit: "cover" }} />
      {m.caption ? (
        <Text class={`px-3.5 pt-2 text-[16px] ${own ? "text-primary-foreground" : "text-foreground"}`}>{m.caption}</Text>
      ) : null}
      <BadgeLine badges={props.row.badges} faint={faint} class="px-3.5 pb-1.5 pt-1" />
    </View>
  );
}

function PollCard(props: { message: Message; row: Row; poll: Poll; vote: boolean; end: boolean; onEnd: () => void }) {
  const poll = props.poll;
  const total = Math.max(1, poll.voter_count);
  const shown = poll.results_visible || poll.is_ended;
  return (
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
            onPress={() => props.vote && act("vote", { event_id: props.message.event_id, answer: answer.id })}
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
                {answer.voters.length ? (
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
        {props.end ? (
          <View role="button" onPress={props.onEnd}>
            <Text class="text-[13px] font-semibold text-primary">End poll</Text>
          </View>
        ) : null}
      </View>
      <BadgeLine badges={props.row.badges} faint="text-muted-foreground" />
    </View>
  );
}

/** A line in the middle (a join, a deleted or unreadable message), with
 * a warning where it has one. */
function Line(props: { row: Row; text: string }) {
  const b = props.row.badges;
  return (
    <View class="items-center">
      <Text class="text-[12px] text-muted-foreground text-center">{props.text}</Text>
      {b.warning || b.pinned ? (
        <BadgeLine badges={{ ...b, status: "" }} faint="text-muted-foreground" />
      ) : null}
    </View>
  );
}

/** Two taps on the same message within this long (milliseconds) are a
 * double tap. */
const DOUBLE_TAP_MS = 350;
let lastTap: { id: string; at: number } | null = null;

/** `body` taking a double tap on the iPhone, where one can react to `m`.
 * What it does is read at the tap: a row is drawn once, and the setting
 * may have changed since. */
function tappable(body: JSX.Element, m: Message, picture: string | undefined, run: (does: Does) => void): JSX.Element {
  const doubleTap = () => String(settings()?.prefs?.double_tap_reaction ?? "");
  if (onDesktop() || !rowOf(m, { picture, favourites: [], doubleTap: "?" }).doubleTap) return body;
  const tapped = () => {
    const now = Date.now();
    const double = lastTap?.id === m.event_id && now - lastTap.at < DOUBLE_TAP_MS;
    // A third tap starts over.
    lastTap = double ? null : { id: m.event_id, at: now };
    const does = double ? rowOf(m, { picture, favourites: [], doubleTap: doubleTap() }).doubleTap : null;
    if (does) run(does);
  };
  return <View onPress={tapped}>{body}</View>;
}

/** A message as its row says (`rows.ts`): what it is, its menu, and the
 * reactions, read receipts and thread under it, for every kind alike. */
function MessageRow(props: {
  message: Message;
  first: boolean;
  picture?: string;
  marked: boolean;
  onMode: (mode: Mode) => void;
  onPage: (page: Subpage) => void;
}) {
  const m = props.message;
  const row = rowOf(m, { picture: props.picture, favourites: favourites() });
  const shape = row.shape;
  if (shape.kind === "date") return <Centered text={shape.text} pill />;
  if (shape.kind === "marker") {
    return (
      <View class="flex-row items-center gap-2 px-4 py-2">
        <View class="flex-1 h-px bg-primary" />
        <Text class="text-[11px] font-semibold text-primary">NEW</Text>
        <View class="flex-1 h-px bg-primary" />
      </View>
    );
  }
  const own = m.is_own;
  const run = (does: Does) => carry(does, m, props);
  const body =
    shape.kind === "picture" ? (
      <Picture message={m} row={row} src={shape.src} marked={props.marked} />
    ) : shape.kind === "poll" ? (
      <PollCard message={m} row={row} poll={shape.poll} vote={shape.vote} end={shape.end} onEnd={() => run(endPoll(m))} />
    ) : shape.kind === "line" ? (
      <Line row={row} text={shape.text} />
    ) : (
      <Bubble message={m} row={row} marked={props.marked} />
    );
  const line = shape.kind === "line";
  const side = line ? "items-center" : own && shape.kind !== "poll" ? "items-end" : "items-start";
  const gap = line ? "px-6 py-2" : `px-3 ${props.first || shape.kind === "poll" ? "pt-2.5" : "pt-0.5"}`;
  return (
    <View class={`${gap} ${side}`}>
      {!own && props.first && (shape.kind === "bubble" || shape.kind === "picture") ? (
        <Text class="text-[12px] font-semibold ml-3 mb-0.5" style={{ color: m.sender_color || colorOf(m.sender_name) }}>
          {m.sender_name}
        </Text>
      ) : null}
      {row.menu.length ? (
        <MessageMenu
          items={row.menu}
          onSelect={({ id }) => {
            const does = chosen(row.menu, id);
            if (does) run(does);
          }}
          trigger={tappable(body, m, props.picture, run)}
        />
      ) : (
        body
      )}
      {row.reactions.length ? <Reactions message={m} own={own} /> : null}
      {row.readBy ? (
        <Text class={`mt-0.5 mx-3 text-[11px] text-muted-foreground line-clamp-1 ${own ? "text-right" : ""}`}>
          {row.readBy}
        </Text>
      ) : null}
      {row.thread ? (
        <View role="button" onPress={() => row.thread && run(row.thread.does)} class="mt-1 mx-3 flex-row gap-1">
          <Text class="text-[13px] font-semibold text-primary">{row.thread.replies}</Text>
          {row.thread.newest ? (
            <Text class="line-clamp-1 shrink text-[13px] text-muted-foreground">{`· ${row.thread.newest}`}</Text>
          ) : null}
        </View>
      ) : null}
    </View>
  );
}

export function Conversation(props: {
  room: string;
  thread?: string | null;
  onInfo?: () => void;
  onPage: (page: Subpage) => void;
}) {
  // Rust says whether the thread shown is the pinned messages (this
  // page is made once it is open): nothing is written there.
  const pinnedView = !!props.thread && openPinned();
  const box = pinnedView
    ? null
    : new Composer({
        room: props.room,
        thread: props.thread ?? null,
        act,
        ask: askRust,
        openEmoji: (asked) => props.onPage({ name: "emoji", asked }),
      });
  const title = () =>
    props.thread ? (pinnedView ? "Pinned" : "Thread") : roomOf(props.room)?.name ?? "";
  // Who is writing, in Rust's words.
  const subtitle = () => typing();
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
  const end = endKey(props.room, props.thread ?? null);
  ends.set(end, toNewest);
  cleanup(() => {
    if (ends.get(end) === toNewest) ends.delete(end);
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
          timer = setTimeout(() => apply({ type: "revealed", event_id: id }), 2000);
        }, 400);
      } else if (tries++ < 20) {
        timer = setTimeout(jump, 200);
      } else {
        apply({ type: "revealed", event_id: id });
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
                    <MessageRow
                      message={m}
                      first={firsts().has(keyOf(m))}
                      picture={m.picture}
                      marked={reveal() === m.event_id}
                      onMode={(next) => box?.setMode(next)}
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
        {box ? <MessageBox model={box} onPage={props.onPage} sent={toNewest} /> : null}
      </View>
    </Page>
  );
}
