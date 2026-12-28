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
  createAnimatedValue,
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
  type Signal,
} from "nsh";
import { AlertDialog } from "nsh/base";
import {
  act,
  apply,
  ask as askRust,
  askPreview,
  catchUp,
  favourites,
  items,
  linkPreviews,
  nextUnread,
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
  type CatchUp,
  type Message,
  type Poll,
  type Reaction,
} from "./bridge";
import { Composer, type Mode } from "./composer";
import { MessageMenu } from "./Menu";
import { chosen, endPoll, rowOf, type Badges, type Content, type Does, type Question, type Row } from "./rows";
import { MessageBox } from "./MessageBox";
import { askWhen } from "./Reminders";
import { Page } from "./Page";
import { clock, day } from "./format";
import { hint } from "./hint";
import { colorOf, header } from "./theme";

/** A message's key in the list: its event id, which stays; the SDK's
 * item key (`key`) only while it is being sent (no id yet). */
function keyOf(m: Message): string {
  return m.event_id || `local:${m.key}`;
}

/** A row's key among the conversation's: the timeline's own id, which a
 * message keeps when it reaches the server (its event id comes then). */
function rowKey(m: Message, index: number): string {
  return m.key ? `k:${m.key}` : `${keyOf(m)}#${index}`;
}

/** A page the conversation opens above itself. */
export type Subpage =
  | { name: "forward"; event_id: string }
  // A reaction to `event_id`; without it, an emoji for the message box
  // that asked (`asked`, its question's number, which the pick answers).
  | { name: "emoji"; event_id?: string; asked?: number }
  | { name: "poll" }
  | { name: "edits"; event_id: string }
  // When to be reminded of `event_id`: a message of the conversation
  // shown, or, with `room`, the reminder that message of it has already
  // (from the list of them).
  | { name: "remind"; event_id: string; room?: string }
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

/** The classes of a run of Rust's Markdown, by its styles. */
export function runClass(styles: string[]): string {
  return [
    styles.includes("bold") || styles.includes("heading") ? "font-semibold" : "",
    styles.includes("italic") ? "italic" : "",
    styles.includes("strike") ? "line-through" : "",
    styles.includes("code") ? "font-mono text-[14px]" : "",
    styles.includes("quote") ? "opacity-80" : "",
  ].join(" ");
}

/** Rust's blocks of a message (styled runs, code blocks) as native text. */
function Blocks(props: { blocks: Block[]; own: boolean }) {
  const color = props.own ? "text-primary-foreground" : "text-foreground";
  const link = props.own ? "underline text-primary-foreground" : "underline text-primary";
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

/** Whether a long message is shown whole, and how tall its text was laid
 * out. Kept beside the row, not in it: a row is drawn anew whenever
 * something about its message changes (somebody read it, a reaction),
 * which folded again what had just been opened. */
interface Fold {
  open: Signal<boolean>;
  height: Signal<number>;
}
const newFold = (): Fold => ({ open: signal(false), height: signal(0) });

/** A message's text folded after the lines the preferences say
 * (`long_messages`, 0: never), with "Show more" under it and "Show less"
 * once open. Its height is measured as laid out, at the bubble's width. */
function Folded(props: { fold: Fold; class: string; children: JSX.Element }) {
  const { open, height } = props.fold;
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
    case "page": {
      const page = does.page;
      // A reminder's time is asked with the system's own picker where
      // it has one, and no page comes.
      if (page.name === "remind") return void askWhen(page, () => props.onPage(page));
      return props.onPage(page);
    }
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

/** A bubble of words or a file: what it holds is its row's (`Content`). */
function Bubble(props: { message: Message; row: Row; content: Content; marked: boolean; fold: Fold }) {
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
      <Folded fold={props.fold} class={own ? "text-primary-foreground/80" : "text-primary"}>{(() => {
        const content = props.content;
        switch (content.kind) {
          case "file":
            return (
              <View role="button" onPress={() => openMedia(m.event_id)} class="flex-row items-center gap-2.5">
                <View class={`w-10 h-10 rounded-xl items-center justify-center ${own ? "bg-black/15" : "bg-muted"}`}>
                  <Text class="text-[18px]">{content.icon}</Text>
                </View>
                <View class="shrink">
                  <Text class={`line-clamp-2 text-[15px] font-medium ${textClass}`}>{content.name}</Text>
                  <Text class={`text-[12px] ${faint}`}>{content.hint}</Text>
                </View>
              </View>
            );
          case "emote":
            return <Text class={`text-[16px] italic ${textClass}`}>{content.text}</Text>;
          case "rich":
            return <Blocks blocks={content.blocks} own={own} />;
          case "plain":
            return <Text class={`text-[16px] leading-[21px] ${textClass}`}>{content.text}</Text>;
        }
      })()}</Folded>
      {m.preview_link ? <LinkCard url={m.preview_link} own={own} /> : null}
      <BadgeLine badges={props.row.badges} faint={faint} class="mt-0.5" />
    </View>
  );
}

const bubbleClass = (own: boolean) =>
  own ? "bg-primary rounded-[20px] rounded-br-md" : "bg-card rounded-[20px] rounded-bl-md border border-border";

/** How wide a bubble may be. */
const bubbleWidth = () => Math.round(Math.min(paneWidth(), 900) * 0.78);

/** A poll's card: most of the pane's width (its row's padding off). */
const pollWidth = () => Math.round((Math.min(paneWidth(), 900) - 24) * 0.85);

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
    // A width in points: around it are views as wide as what they hold
    // (the menu, the swipe), where a share of the width is none, and a
    // long line of voters made the card wider than the screen.
    <View testID="poll" class="rounded-[20px] bg-card border border-border p-3.5 gap-2" style={{ width: pollWidth() }}>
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

/** How much of what was read shows above the line over the unread
 * messages when a conversation opens at it (points). */
const MARKER_ABOVE = 96;
/** An opening conversation shows once its layout was quiet this long
 * (ms), at the latest after `PLACED_LATEST`; it is kept where it starts
 * as its rows and pictures come for `PLACING`. */
/** How many of the newest messages say that a list is the same
 * conversation's as the one shown. */
const SAME_TAIL = 8;
const PLACED_QUIET = 90;
const PLACED_LATEST = 600;
const PLACING = 2500;

/** Pulled left by more than this (points), a message is replied to. */
const SWIPE_TO_REPLY = 60;

/** `child` on the iPhone, pulled left to reply: it follows the finger,
 * an arrow shows behind it, and it springs back. Only a drag mostly to
 * the left starts it, so scrolling stays the list's, and a swipe to the
 * right is the system's alone: back to the room list, from anywhere on
 * a conversation full of messages. */
function SwipeToReply(props: { children: JSX.Element; onReply: () => void }) {
  const x = createAnimatedValue(0);
  const moved = x.interpolate({ inputRange: [-90, 0], outputRange: [-90, 0], extrapolate: "clamp" });
  return (
    <View
      testID="swipe-to-reply"
      pan={{ x }}
      panActivation={{ direction: "left", activeOffsetX: 14, failOffsetY: 12 }}
      onPanEnd={(e) => {
        if (!e.cancelled && e.translation.x < -SWIPE_TO_REPLY) props.onReply();
        void x.spring(0);
      }}
    >
      <View class="absolute right-0 top-0 bottom-0 justify-center pr-1" style={{ opacity: x.interpolate({ inputRange: [-SWIPE_TO_REPLY, -16], outputRange: [1, 0], extrapolate: "clamp" }) }}>
        <Text class="text-[20px] text-primary">↩</Text>
      </View>
      <View style={{ transform: [{ translateX: moved }] }}>{props.children}</View>
    </View>
  );
}

/** A message as its row says (`rows.ts`): what it is, its menu, and the
 * reactions, read receipts and thread under it, for every kind alike. */
function MessageRow(props: {
  message: Message;
  first: boolean;
  picture?: string;
  marked: boolean;
  fold: Fold;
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
  // Swiped right, a message is replied to, where the menu offers it.
  const reply = chosen(row.menu, "reply");
  const swipeable = (child: JSX.Element) =>
    reply && !onDesktop() ? <SwipeToReply onReply={() => run(reply)}>{child}</SwipeToReply> : child;
  const body =
    shape.kind === "picture" ? (
      <Picture message={m} row={row} src={shape.src} marked={props.marked} />
    ) : shape.kind === "poll" ? (
      <PollCard message={m} row={row} poll={shape.poll} vote={shape.vote} end={shape.end} onEnd={() => run(endPoll(m))} />
    ) : shape.kind === "line" ? (
      <Line row={row} text={shape.text} />
    ) : (
      <Bubble message={m} row={row} content={shape.content} marked={props.marked} fold={props.fold} />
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
      {swipeable(
        row.menu.length ? (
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
        ),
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

/** The pass through unread chats over the message box, in Rust's words:
 * how far it is, the chat going on leads to (a press: on to it; with
 * none left, the end), that chat skipped without being opened, so that
 * it stays unread, and the pass stopped. Once it is through: the second
 * pass it offers over what became unread meanwhile, or done. */
function CatchUpLine(props: { pass: CatchUp }) {
  const pass = props.pass;
  const step = (step: "next" | "skip" | "again" | "stop") => act("catch_up_step", { step });
  const small = "h-8 px-3 rounded-full items-center justify-center border border-border active:opacity-60";
  return (
    <View testID="catch-up" class="flex-row flex-wrap items-center gap-2 px-3 pt-1 pb-1.5">
      <Text testID="catch-up-line" class="text-[13px] font-semibold text-muted-foreground">
        {pass.line}
      </Text>
      {pass.running ? (
        <View
          testID="catch-up-next"
          role="button"
          accessibilityLabel={pass.next ? `Next of ${pass.label}: ${pass.next_name}` : `Finish ${pass.label}`}
          onPress={() => step("next")}
          class="h-8 max-w-[60%] flex-row items-center gap-2 px-3.5 rounded-full bg-card border border-border active:opacity-60"
        >
          <View class="w-2 h-2 rounded-full bg-primary" />
          <Text class="shrink text-[14px] font-semibold text-foreground line-clamp-1">
            {pass.next ? pass.next_name : "Finish"}
          </Text>
          <Text class="text-[16px] text-primary">›</Text>
        </View>
      ) : (
        <View
          testID="catch-up-again"
          role="button"
          accessibilityLabel={`Go through what is new in ${pass.label}`}
          onPress={() => step("again")}
          class="h-8 flex-row items-center gap-2 px-3.5 rounded-full bg-card border border-border active:opacity-60"
        >
          <Text class="text-[14px] font-semibold text-foreground">Go through them</Text>
          <Text class="text-[16px] text-primary">›</Text>
        </View>
      )}
      {pass.running && pass.next ? (
        <View
          testID="catch-up-skip"
          role="button"
          accessibilityLabel={`Skip ${pass.next_name}: it stays unread`}
          tooltip={hint("Skip it: it stays unread")}
          onPress={() => step("skip")}
          class={small}
        >
          <Text class="text-[13px] text-foreground">Skip</Text>
        </View>
      ) : null}
      <View
        testID="catch-up-stop"
        role="button"
        accessibilityLabel={pass.running ? `Stop catching up with ${pass.label}` : "Done"}
        onPress={() => step("stop")}
        class={small}
      >
        <Text class="text-[13px] text-muted-foreground">{pass.running ? "Stop" : "Done"}</Text>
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
  // In reading order, with the pictures that came. A row is drawn again
  // only for another message object (`reduce` keeps the object of one
  // that did not change): a message whose picture came is a copy with
  // it, made once for that message and picture.
  const withPicture = new WeakMap<Message, Message>();
  // The messages shown last: the same ones told again are not placed anew.
  let last: Message[] = [];
  // Whether this page's conversation is the one Rust has open: a room's
  // page stays under its thread's (the iPhone's stack), and what Rust
  // tells then is the thread's. It keeps the messages it had, and a
  // message looked for is looked for only on the page it is in.
  const isOpen = () => openRoom() === props.room && openThread() === (props.thread ?? null);
  let held: Message[] = [];
  const ours = computed(() => {
    if (isOpen()) held = items();
    return held;
  });
  const revealed = () => (isOpen() ? reveal() : null);
  const shown = computed(() => {
    const got = pictures();
    return ours().map((m) => {
      const url = m.image ? got[m.event_id] : undefined;
      if (!url) return m;
      const made = withPicture.get(m);
      if (made?.picture === url) return made;
      const copy = { ...m, picture: url };
      withPicture.set(m, copy);
      return copy;
    });
  });
  // At the end, the view stays at the end as messages come.
  let scroller: ScrollRef | undefined;
  // Read untracked: following it must not run the effects below again
  // at every scroll.
  const atEnd = signal(true);
  const isAtEnd = () => untracked(atEnd);
  // Whether the user drags or flings the conversation (only that leaves
  // the end), and how tall its messages were last laid out.
  let userScrolls = false;
  let contentHeight = 0;
  // One scroll to the end for all that ask for it at once (a new
  // message, its row laid out, its picture): each used to scroll on its
  // own, and one that jumped cut off the one that glided, which showed as
  // a stutter. While it glides, what asks next glides too.
  let ending: ReturnType<typeof setTimeout> | undefined;
  let glide = false;
  let glidesUntil = 0;
  const toEnd = (animated: boolean) => {
    // A conversation still being placed is put where it starts, at once.
    if (placing) return void place();
    // Nothing gliding: at once, so that what grew is not seen out of
    // place until a timer runs.
    if (!animated && !glide && Date.now() >= glidesUntil) {
      scroller?.scrollToEnd({ animated: false });
      return;
    }
    glide ||= animated || Date.now() < glidesUntil;
    if (ending) clearTimeout(ending);
    ending = setTimeout(() => {
      ending = undefined;
      if (glide) glidesUntil = Date.now() + 350;
      scroller?.scrollToEnd({ animated: glide });
      glide = false;
    }, 60);
  };
  cleanup(() => ending && clearTimeout(ending));
  // Where the line over the unread messages is in the scroll view.
  let markerTop: number | undefined;
  // A conversation that opens is placed where it starts (its end, or
  // the line over what is unread) and shown once it is there. Its
  // messages come in parts and are laid out from the top, and their
  // pictures after them: every layout while it is being placed puts it
  // there again at once, without a glide, and it shows (fading in) when
  // the layout has been quiet for a moment. Placing ends when the user
  // scrolls, or some seconds after the opening.
  let placing: "end" | "marker" | undefined;
  const seen = createAnimatedValue(1);
  let quiet: ReturnType<typeof setTimeout> | undefined;
  let latest: ReturnType<typeof setTimeout> | undefined;
  let placed: ReturnType<typeof setTimeout> | undefined;
  let hidden = false;
  const show = () => {
    if (quiet) clearTimeout(quiet);
    if (latest) clearTimeout(latest);
    quiet = latest = undefined;
    if (!hidden) return;
    hidden = false;
    void seen.timing(1, { duration: 160 });
  };
  const place = () => {
    if (!placing) return;
    if (placing === "marker") {
      // Not laid out yet: its row's layout places again.
      if (markerTop === undefined) return;
      scroller?.scrollTo({ y: Math.max(0, markerTop - MARKER_ABOVE), animated: false });
    } else {
      scroller?.scrollToEnd({ animated: false });
    }
    if (hidden) {
      if (quiet) clearTimeout(quiet);
      quiet = setTimeout(show, PLACED_QUIET);
    }
  };
  const stopPlacing = () => {
    placing = undefined;
    if (placed) clearTimeout(placed);
    placed = undefined;
    show();
  };
  const startPlacing = (at: "end" | "marker", hide: boolean) => {
    if (ending) clearTimeout(ending);
    ending = undefined;
    glide = false;
    glidesUntil = 0;
    placing = at;
    atEnd.set(at === "end");
    if (hide) {
      hidden = true;
      seen.set(0);
    }
    if (latest) clearTimeout(latest);
    // At the latest: never left unseen. A line over the unread ones that
    // was never laid out: the end, as without it.
    latest = setTimeout(() => {
      if (placing === "marker" && markerTop === undefined) {
        placing = "end";
        atEnd.set(true);
      }
      place();
      show();
    }, PLACED_LATEST);
    if (placed) clearTimeout(placed);
    placed = setTimeout(() => {
      placed = undefined;
      placing = undefined;
    }, PLACING);
    // What is laid out already.
    setTimeout(place, 0);
  };
  cleanup(() => {
    for (const timer of [quiet, latest, placed]) if (timer) clearTimeout(timer);
  });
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
  // Read by the scroll view's content: only whether there is a message,
  // so that the rows are not all made again at every change.
  const empty = computed(() => shown().length === 0);
  // A new message at the end is scrolled to; other changes (read
  // receipts, reactions, pictures) only grow the rows, which the content's
  // layout follows below without an animation of its own.
  let newest = "";
  effect(() => {
    const list = ours();
    const last = list.length ? keyOf(list[list.length - 1]) : "";
    if (last === newest) return;
    newest = last;
    // No glide while the conversation is placed: its messages coming.
    if (isAtEnd()) toEnd(!placing);
  });
  // The keyboard coming or going changes what fits, and so do the line
  // that names the next unread chat and the one that says who is
  // writing: the end stays in view.
  effect(() => {
    keyboardFrame();
    nextUnread();
    catchUp();
    typing();
    if (isAtEnd()) toEnd(false);
  });
  // A conversation Rust opened anew (back from a thread) starts at its
  // newest message, once its messages are there.
  let shownFor = -1;
  effect(() => {
    const count = opened();
    const list = ours();
    if (!list.length) return;
    // The messages shown before, or told anew: the newest of those are
    // among these.
    const ids = new Set(list.slice(-SAME_TAIL).map((m) => m.event_id).filter(Boolean));
    const same = last.slice(-SAME_TAIL).some((m) => ids.has(m.event_id));
    last = list;
    if (count === shownFor) return;
    shownFor = count;
    // Not when a message is to be shown instead (a search hit).
    if (untracked(revealed)) return;
    // The conversation that is shown, told again (the app coming back
    // from another one): it is not hidden to be placed anew, which
    // showed as a flash. At its end it stays there; scrolled elsewhere,
    // where the user left it.
    if (same) {
      if (isAtEnd()) startPlacing("end", false);
      return;
    }
    // With unread messages, at the line over them (some of what was
    // read above it), not at the end, which would pass them by.
    markerTop = undefined;
    startPlacing(list.some((m) => m.kind === "ReadMarker") ? "marker" : "end", true);
  });
  // Where each message is in the scroll view (its rows' layout), to jump to.
  const rowTop = new Map<string, number>();
  // A message asked for (a search hit, a reply's original): scrolled to and
  // marked for a moment, once it is laid out (it may come with older ones).
  // It comes after the conversation's messages, which have begun to be
  // placed at the end or the line over the unread ones: that placing
  // ends, or it would scroll the message away again.
  effect(() => {
    const id = revealed();
    if (!id) return;
    stopPlacing();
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
      // The room's name opens its info too: larger than the button, and
      // nearer the thumb.
      headerTitle={
        props.onInfo && !onDesktop() ? (
          <View testID="title" role="button" accessibilityHint="Room info" onPress={props.onInfo} class="px-3 py-1.5 active:opacity-60">
            <Text class="text-[17px] font-semibold text-foreground line-clamp-1">{() => title()}</Text>
          </View>
        ) : undefined
      }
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
            testID="messages"
            ref={(ref: ScrollRef) => (scroller = ref)}
            class="flex-1"
            contentClass="pb-2 grow justify-end"
            keyboardDismissMode="interactive"
            scrollEventThrottle={100}
            onScroll={(e: ScrollEvent) => {
              const now = e.offset.y + e.size.height >= e.contentSize.height - 120;
              // Away from the end only by the user's hand: a scroll to the
              // end that fell short of rows laid out after it (messages that
              // came with the room's opening, their pictures) is no reason
              // to stay where it stopped.
              if (now !== isAtEnd() && (now || userScrolls)) atEnd.set(now);
            }}
            onScrollDragStart={() => {
              userScrolls = true;
              // The user's hand ends the placing.
              stopPlacing();
            }}
            onScrollDragEnd={(e: { offset: { y: number } }) => {
              userScrolls = false;
              // Dragged at the very top: the messages before these.
              if (e.offset.y < 40) act("load_older");
            }}
            onMomentumStart={() => (userScrolls = true)}
            onMomentumEnd={() => (userScrolls = false)}
          >
            {/* Grown (rows laid out, pictures come), the end stays in view. */}
            <View testID="messages-content" style={{ opacity: seen }} onLayout={({ bounds }) => {
              if (bounds.size.height !== contentHeight) {
                contentHeight = bounds.size.height;
                if (placing) place();
                else if (isAtEnd()) toEnd(false);
              }
            }}>
            {() =>
              empty() ? (
                <View class="items-center p-10">
                  <Text class="text-muted-foreground">{pinnedView ? "Nothing pinned." : ""}</Text>
                </View>
              ) : (
                // Kept by message: a row is made again only when its
                // message changed, never all of them (they would jump).
                <Each of={shown()} key={rowKey}>
                  {(item) => {
                    const marked = computed(() => revealed() === item().event_id);
                    const fold = newFold();
                    return (
                      <View
                        onLayout={({ bounds }) => {
                          if (item().kind === "ReadMarker" && markerTop !== bounds.origin.y) {
                            markerTop = bounds.origin.y;
                            if (placing === "marker") place();
                          }
                          if (item().event_id) rowTop.set(item().event_id, bounds.origin.y);
                        }}
                      >
                        {() => {
                          const m = item();
                          return (
                            <MessageRow
                              message={m}
                              first={!m.continues}
                              picture={m.picture}
                              marked={marked()}
                              fold={fold}
                              onMode={(next) => box?.setMode(next)}
                              onPage={props.onPage}
                            />
                          );
                        }}
                      </View>
                    );
                  }}
                </Each>
              )
            }
            </View>
          </Scroll>
          {() =>
            atEnd() ? null : (
              <View
                role="button"
                accessibilityLabel="To the newest message"
                tooltip={hint("To the newest message")}
                onPress={toNewest}
                class="absolute right-3 bottom-3 w-10 h-10 rounded-full items-center justify-center bg-card border border-border shadow-md"
              >
                <Text class="text-[18px] font-bold text-foreground">↓</Text>
              </View>
            )
          }
        </View>
        {/* Who is writing: right under the messages, over the line below. */}
        {() => (subtitle() ? <Text testID="typing" class="px-4 pt-1 pb-1 text-[12px] text-muted-foreground">{subtitle()}</Text> : null)}
        {/* The next chat with something unread, without going back to
            the list (the desktop has the list beside it): in a line of
            its own over the message box, so that it covers no message. */}
        {() => {
          // A pass through the unread chats of an account or section
          // (begun from its line in the room list) takes its place: on
          // the desktop too, which has no other way to go on with it.
          const pass = catchUp();
          if (pass) return <CatchUpLine pass={pass} />;
          const next = onDesktop() ? undefined : roomOf(nextUnread());
          return next ? (
            <View class="flex-row px-3 pt-1 pb-1.5">
              <View
                testID="next-unread"
                role="button"
                accessibilityLabel={`Next unread: ${next.name}`}
                onPress={() => act("open", { room: next.id })}
                class="h-8 max-w-[80%] flex-row items-center gap-2 px-3.5 rounded-full bg-card border border-border active:opacity-60"
              >
                <View class="w-2 h-2 rounded-full bg-primary" />
                <Text class="shrink text-[14px] font-semibold text-foreground line-clamp-1">{next.name}</Text>
                <Text class="text-[16px] text-primary">›</Text>
              </View>
            </View>
          ) : null;
        }}
        {box ? <MessageBox model={box} onPage={props.onPage} sent={toNewest} /> : null}
      </View>
    </Page>
  );
}
