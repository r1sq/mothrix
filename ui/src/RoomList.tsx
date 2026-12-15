// SPDX-License-Identifier: MPL-2.0
//
// The room list: Rust's lines (sections, folded ones, rooms) as an iOS
// list with a large title, avatars and unread badges; what is done from
// it sits in a bar at the bottom, where the thumb is.

import { Canvas, computed, createAnimatedValue, Image, List, Path2D, safeAreaInsets, Text, View, type JSX } from "nsh";
import { AlertDialog, Avatar } from "nsh/base";
import { ask } from "./Ask";
import { act, accounts, avatars, lines, onDesktop, rooms, settings, type Line, type Room } from "./bridge";
import { ItemMenu } from "./Menu";
import { moth } from "./moth";
import { Page } from "./Page";
import { when } from "./format";
import { avatarStyle, header } from "./theme";

function Badge(props: { unread: number; mentions: number }) {
  return () =>
    props.mentions > 0 ? (
      <View
        class="min-w-6 h-6 px-2 rounded-full items-center justify-center"
        style={{ backgroundColor: settings()?.theme.mention ?? "#e8608f" }}
      >
        <Text class="text-xs font-bold text-background">@{props.mentions}</Text>
      </View>
    ) : props.unread > 0 ? (
      <View class="min-w-6 h-6 px-2 rounded-full items-center justify-center bg-primary">
        <Text class="text-xs font-bold text-primary-foreground">{props.unread}</Text>
      </View>
    ) : null;
}

/** What a pass through unread chats is begun with from a line where
 * Rust says one begins (`catch_up`): its account's place in the list, or
 * its own section's name. */
export function passOf(line: Line): { account: number } | { section: string } | undefined {
  if (!line.catch_up) return undefined;
  if (line.row.type === "account") return { account: line.row.index };
  if (line.row.type === "header" || line.row.type === "folded") return { section: line.row.title };
  return undefined;
}

/** The menu of an account's line or a section's header: "Catch up" where
 * a pass begins there, none elsewhere. */
export function headerMenu(line: Line) {
  return passOf(line) ? [{ id: "catch_up", label: "Catch up", icon: "checklist" }] : [];
}

/** A header with its menu (held on the iPhone, a right click on the
 * desktop); as it is where it has none. */
function WithHeaderMenu(props: { line: Line; trigger: JSX.Element }) {
  const items = headerMenu(props.line);
  if (!items.length) return props.trigger;
  return (
    <ItemMenu
      items={items}
      title={props.line.label}
      onSelect={({ id }) => {
        const pass = passOf(props.line);
        if (id === "catch_up" && pass) act("catch_up", pass);
      }}
      trigger={props.trigger}
    />
  );
}

function SectionHeader(props: { line: Line }) {
  const fold = () => {
    if (props.line.foldable && props.line.target.type === "fold") act("fold", { key: props.line.target.key });
  };
  return (
    <WithHeaderMenu
      line={props.line}
      trigger={
    <View
      role="button"
      onPress={fold}
      class={`flex-row items-center justify-between pr-5 pb-1.5 ${props.line.indent ? "pt-3" : "pt-5"}`}
      style={{ paddingLeft: props.line.indent ? 36 : 20 }}
    >
      <Text
        class={`text-[13px] tracking-wide text-muted-foreground ${props.line.indent ? "font-medium" : "font-semibold"}`}
      >
        {props.line.label}
      </Text>
      <View class="flex-row items-center gap-2">
        {() =>
          props.line.folded && (props.line.unread > 0 || props.line.mentions > 0) ? (
            <Badge unread={props.line.unread} mentions={props.line.mentions} />
          ) : null
        }
        {() =>
          props.line.foldable ? (
            <Text class="text-[13px] text-muted-foreground">{props.line.folded ? "›" : "⌄"}</Text>
          ) : null
        }
      </View>
    </View>
      }
    />
  );
}

/** The rooms by their key, made again when the list is another. */
let keyedFrom: Room[] | undefined;
let keyed = new Map<string, Room>();

/**
 * The room a line is about, by the key the line names: never by its place
 * in the list, which a list of rooms sorted anew since may give to
 * another room (lines and rooms come as two events).
 */
export function roomOf(line: Line): Room | undefined {
  if (line.target.type !== "room") return undefined;
  const list = rooms();
  if (list !== keyedFrom) {
    keyedFrom = list;
    keyed = new Map(list.map((room) => [room.id, room]));
  }
  return keyed.get(line.target.key);
}

/** What shows beside a room: its picture, initials, or nothing. */
const avatarMode = () => settings()?.prefs.avatars ?? "pictures";

/** What a room's row is drawn from besides its line and room. */
export interface RowHow {
  /** Beside a room: "pictures", "initials" or "off". */
  avatars: string;
  /** Its picture came. */
  picture: boolean;
  /** The list's order (the preference `sort`). */
  sort: string;
}

/** Everything a room's row shows, from its line, its room and `how`
 * alone: the row draws only this, and its key in the list is made of it
 * (`rowKey`), so that no change of what it shows keeps an old row. */
export function roomRow(line: Line, room: Room | undefined, how: RowHow) {
  const news = line.unread > 0 || line.mentions > 0;
  const subtitle = (() => {
    if (!room) return "";
    if (room.is_invite) return "Invitation";
    // Its words and who wrote them come from Rust as they are shown.
    if (room.latest_line) return room.latest_line;
    return room.topic || (room.is_dm ? "Direct chat" : "");
  })();
  const menu = [
    { id: "pin", label: room?.favourite ? "Unpin" : "Pin", icon: room?.favourite ? "pin.slash" : "pin" },
    news
      ? { id: "read", label: "Mark as read", icon: "checkmark.message" }
      : { id: "unread", label: "Mark as unread", icon: "message.badge" },
    { id: "low", label: room?.low_priority ? "Not low priority" : "Low priority", icon: "arrow.down.to.line" },
    { id: "section", label: "Move to section…", icon: "folder" },
    // An own section keeps an order of its rooms, shown when the list
    // is sorted by it.
    ...(!line.own
      ? []
      : how.sort === "own"
        ? [
            { id: "up", label: "Move up", icon: "arrow.up" },
            { id: "down", label: "Move down", icon: "arrow.down" },
          ]
        : [{ id: "order", label: "Order by hand", icon: "arrow.up.arrow.down" }]),
  ];
  return {
    label: line.label,
    /** The name its initials are made of. */
    name: room?.name ?? line.label,
    indent: line.indent,
    unread: line.unread,
    mentions: line.mentions,
    news,
    subtitle,
    time: room?.latest?.ts_ms ?? 0,
    avatars: how.avatars,
    picture: how.picture,
    menu,
    // What a swipe on the iPhone does, by the way the row is pulled: to
    // the left read or unread, to the right the pin. An invitation is
    // asked about by a press, and takes neither.
    swipe:
      !room || room.is_invite
        ? null
        : {
            left: news ? { id: "read", label: "Read" } : { id: "unread", label: "Unread" },
            right: { id: "pin", label: room.favourite ? "Unpin" : "Pin" },
          },
  };
}

/** The lines for a list that grows from the bottom (nsh's `inverted`:
 * the first item is the lowest): each header's rooms in their order
 * from the bottom up, the first one lowest, and the header after them,
 * so above them; an account's line above all of its sections. A
 * section's own rooms stay under its header and a subsection's under
 * its own, which so comes above its parent's; a section with rooms only
 * in its subsections stays above those. */
export function fromBottom(lines: Line[]): Line[] {
  const out: Line[] = [];
  // The headers whose rooms are being listed, each with whether it has one.
  const waiting: { line: Line; rooms: boolean }[] = [];
  const account = (line: Line) => line.row.type === "account";
  // The headers that end here; an account's line only where `all`.
  const close = (all: boolean) => {
    while (waiting.length && (all || !account(waiting[waiting.length - 1].line))) out.push(waiting.pop()!.line);
  };
  for (const line of lines) {
    const above = waiting[waiting.length - 1];
    if (line.row.type === "room") {
      out.push(line);
      if (above) above.rooms = true;
      continue;
    }
    // A subsection right under its still empty parent keeps it above.
    const under = line.indent && above && !account(above.line) && !above.line.indent && !above.rooms;
    if (!under) close(account(line));
    waiting.push({ line, rooms: false });
  }
  close(true);
  return out;
}

/** How the rows are drawn now (read where the list or a row is drawn). */
function rowHow(line: Line): RowHow {
  return {
    avatars: avatarMode(),
    picture: line.target.type === "room" && !!avatars()[line.target.key],
    sort: String(settings()?.prefs.sort ?? ""),
  };
}

/** A line's key in the list: with everything its row shows, since nsh
 * 0.8 keeps a row's content while its key stays. A room's line by its
 * room (and `roomRow`, which is what its row draws); a header's by its
 * place and the line itself, all of which it shows. */
export function rowKey(line: Line, index: number): string {
  if (line.target.type !== "room") return `${line.target.key}#${index}|${JSON.stringify(line)}`;
  return `${line.target.key}|${JSON.stringify(roomRow(line, roomOf(line), rowHow(line)))}`;
}

function RoomRow(props: { line: Line }) {
  const entry = () => roomOf(props.line);
  const key = () => (props.line.target.type === "room" ? props.line.target.key : "");
  const row = () => roomRow(props.line, entry(), rowHow(props.line));
  const choose = ({ id }: { id: string }) => {
    const room = entry();
    if (!room) return;
    if (id === "pin") act("favourite", { room: room.id, value: !room.favourite });
    if (id === "read") act("mark_read", { room: room.id });
    if (id === "unread") act("mark_unread", { room: room.id });
    if (id === "low") act("low_priority", { room: room.id, value: !room.low_priority });
    if (id === "section") void moveToSection(room.id, room.name);
    if (id === "up" || id === "down") act("move_in_section", { room: room.id, down: id === "down" });
    if (id === "order") act("set_pref", { name: "sort", value: "own" });
  };
  // An invitation is asked about: joined, declined, or left as it is.
  const open = async () => {
    const room = entry();
    if (!room?.is_invite) return act("open", { room: key() });
    const answer = await AlertDialog.show({
      title: `Join ${room.name}?`,
      description: "You were invited.",
      actions: [
        { id: "join", label: "Join", role: "default" },
        { id: "decline", label: "Decline", role: "destructive" },
        { id: "cancel", label: "Not now", role: "cancel" },
      ],
    });
    if (answer.action === "join") act("accept_invitation", { room: room.id });
    if (answer.action === "decline") act("leave", { room: room.id });
  };
  return (
    <SwipeRow swipe={row().swipe} onSwipe={(id) => choose({ id })}>
    <ItemMenu
      items={row().menu}
      title={row().label}
      onSelect={choose}
      trigger={
        <View
          role="button"
          onPress={() => void open()}
          class="flex-row items-center gap-3 px-4 pt-2 bg-background active:bg-accent"
          style={{ paddingLeft: row().indent ? 32 : 16 }}
        >
          {row().avatars === "off" ? null : (
            <Avatar
              name={row().name}
              src={row().avatars === "pictures" ? avatars()[key()] : undefined}
              // A row made anew (its room got a message) loads its picture
              // again: no initials in between (a picture that fails shows
              // them at once).
              fallbackDelay={Infinity}
              class="w-[52px] h-[52px] rounded-full"
              imageClass="rounded-full"
              fallbackClass="rounded-full items-center justify-center text-[19px] font-semibold text-background"
              fallbackStyle={avatarStyle(row().label)}
            />
          )}
          <View class="flex-1 gap-0.5 border-b border-border/60 pb-2.5 pt-1">
            <View class="flex-row items-center gap-2">
              <Text
                class={`flex-1 line-clamp-1 text-[17px] text-foreground ${row().news ? "font-semibold" : "font-medium"}`}
              >
                {row().label}
              </Text>
              <Text class={`text-[13px] ${row().news ? "text-primary" : "text-muted-foreground"}`}>
                {when(row().time)}
              </Text>
            </View>
            <View class="flex-row items-center gap-2">
              <Text class="flex-1 line-clamp-2 text-[15px] leading-[19px] text-muted-foreground">
                {row().subtitle}
              </Text>
              <Badge unread={row().unread} mentions={row().mentions} />
            </View>
          </View>
        </View>
      }
    />
    </SwipeRow>
  );
}

/** Pulled sideways by more than this (points), a room's row does what
 * that side says. */
const SWIPE_ROW = 72;

/** A room's row on the iPhone, pulled sideways: it follows the finger,
 * what the pull does shows behind it, and it springs back; past
 * `SWIPE_ROW` the release does it. Only a drag mostly sideways starts
 * it, so scrolling stays the list's. */
function SwipeRow(props: {
  swipe: ReturnType<typeof roomRow>["swipe"];
  onSwipe: (id: string) => void;
  children: JSX.Element;
}) {
  const swipe = props.swipe;
  if (onDesktop() || !swipe) return props.children;
  const x = createAnimatedValue(0);
  const reach = SWIPE_ROW + 38;
  const moved = x.interpolate({ inputRange: [-reach, reach], outputRange: [-reach, reach], extrapolate: "clamp" });
  return (
    <View
      testID="swipe-row"
      pan={{ x }}
      panActivation={{ activeOffsetX: 14, failOffsetY: 12 }}
      onPanEnd={(e) => {
        if (!e.cancelled && e.translation.x < -SWIPE_ROW) props.onSwipe(swipe.left.id);
        if (!e.cancelled && e.translation.x > SWIPE_ROW) props.onSwipe(swipe.right.id);
        void x.spring(0);
      }}
    >
      <View
        class="absolute left-0 top-0 bottom-0 justify-center pl-5"
        style={{ opacity: x.interpolate({ inputRange: [16, SWIPE_ROW], outputRange: [0, 1], extrapolate: "clamp" }) }}
      >
        <Text class="text-[15px] font-semibold text-primary">{swipe.right.label}</Text>
      </View>
      <View
        class="absolute right-0 top-0 bottom-0 justify-center pr-5"
        style={{ opacity: x.interpolate({ inputRange: [-SWIPE_ROW, -16], outputRange: [1, 0], extrapolate: "clamp" }) }}
      >
        <Text class="text-[15px] font-semibold text-primary">{swipe.left.label}</Text>
      </View>
      <View style={{ transform: [{ translateX: moved }] }}>{props.children}</View>
    </View>
  );
}

/** Into one of the own sections, a new one, or out of them. */
async function moveToSection(room: string, name: string) {
  const sections = (settings()?.section_rows ?? []).map((row) => row.name);
  const answer = await AlertDialog.show({
    title: `Move ${name} to`,
    presentation: "actionSheet",
    actions: [
      ...sections.map((section) => ({ id: `to:${section}`, label: section })),
      { id: "new", label: "New section…" },
      { id: "none", label: "No own section" },
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (answer.action?.startsWith("to:")) act("move_to_section", { room, section: answer.action.slice(3) });
  if (answer.action === "none") act("move_to_section", { room, section: null });
  if (answer.action === "new") {
    const section = await ask({
      title: "New section",
      description: "A subsection is named Parent/Child.",
      placeholder: "Its name",
      ok: "Move",
      required: true,
    });
    if (section) act("move_to_section", { room, section });
  }
}

/** With several accounts: one account's rooms, or all. */
export async function chooseAccount() {
  const all = accounts();
  const shown = settings()?.account_filter ?? null;
  const answer = await AlertDialog.show({
    title: "Show the rooms of",
    presentation: "actionSheet",
    actions: [
      { id: "all", label: shown === null ? "✓ All accounts" : "All accounts" },
      ...all.map((a, index) => {
        const label = a.own_name ? `${a.own_name} (${a.label})` : a.label;
        return { id: String(index), label: shown === index ? `✓ ${label}` : label };
      }),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (answer.action === "all") act("show_account", { account: null });
  else if (answer.action && answer.action !== "cancel") act("show_account", { account: Number(answer.action) });
}

/** Starting something new: a chat with someone, a room, or joining one;
 * with several accounts, asked for which first. A new chat or room only
 * with an account whose server offers them (not in IServ mode). */
async function startNew() {
  const all = accounts();
  const making = all.some((account) => account.features.new_chats);
  const what = await AlertDialog.show({
    presentation: "actionSheet",
    actions: [
      ...(making
        ? [
            { id: "dm", label: "Chat with someone" },
            { id: "room", label: "New room" },
          ]
        : []),
      { id: "join", label: "Join a room" },
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (!what.action || what.action === "cancel") return;
  const fits = (index: number) => what.action === "join" || all[index]?.features.new_chats;
  let account = settings()?.account_filter ?? 0;
  const choices = all.map((_, index) => index).filter(fits);
  if (settings()?.account_filter != null && !fits(account)) {
    await AlertDialog.show({
      title: "Not with this account",
      description: "IServ's messenger has no new rooms or chats.",
      actions: [{ id: "ok", label: "OK" }],
    });
    return;
  }
  if (choices.length > 1 && settings()?.account_filter == null) {
    const which = await AlertDialog.show({
      title: "With which account?",
      presentation: "actionSheet",
      actions: [
        ...choices.map((index) => {
          const a = all[index];
          return { id: String(index), label: a.own_name ? `${a.own_name} (${a.label})` : a.label };
        }),
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    if (!which.action || which.action === "cancel") return;
    account = Number(which.action);
  } else if (settings()?.account_filter == null) {
    account = choices[0] ?? 0;
  }
  const prompts: Record<string, [string, string]> = {
    dm: ["Chat with", "@someone:server"],
    room: ["New room", "Its name"],
    join: ["Join", "#room:server or a link"],
  };
  const [title, placeholder] = prompts[what.action];
  const value = await ask({ title, placeholder, required: true });
  if (!value) return;
  if (what.action === "dm") act("start_dm", { account, user_id: value });
  if (what.action === "room") act("create_room", { account, name: value });
  if (what.action === "join") act("join", { account, target: value });
}

// The bar's icons, drawn in a 24 point box (SF Symbols exist only in
// the system header).
const gear = (() => {
  const teeth = 8;
  const points: string[] = [];
  for (let i = 0; i < teeth * 4; i++) {
    const angle = ((i + 0.5) / (teeth * 4)) * 2 * Math.PI;
    const radius = i % 4 === 1 || i % 4 === 2 ? 9.6 : 7.4;
    points.push(`${(12 + radius * Math.cos(angle)).toFixed(2)} ${(12 + radius * Math.sin(angle)).toFixed(2)}`);
  }
  return `M${points.join("L")}Z M15 12a3 3 0 1 1-6 0a3 3 0 1 1 6 0`;
})();
const icons = {
  settings: gear,
  unread: "M4 7h16M7 12h10M10 17h4",
  search: "M10.5 17a6.5 6.5 0 1 0 0-13a6.5 6.5 0 0 0 0 13zM15.5 15.5L20 20",
  compose:
    "M12 4H6.5A2.5 2.5 0 0 0 4 6.5v11A2.5 2.5 0 0 0 6.5 20h11a2.5 2.5 0 0 0 2.5-2.5V12M18.4 3.6a2 2 0 0 1 2.9 2.9L12.5 15.3 9 16l.7-3.5z",
};

function Icon(props: { path: string; color: () => string }) {
  return (
    <Canvas
      style={{ width: 24, height: 24 }}
      draw={(cx, size) => {
        cx.scale(size.width / 24, size.height / 24);
        cx.strokeStyle = props.color();
        cx.lineWidth = 1.8;
        cx.lineCap = "round";
        cx.lineJoin = "round";
        cx.stroke(new Path2D(props.path));
      }}
    />
  );
}

function BarButton(props: { icon: string; label: () => string; on?: () => boolean; onPress: () => void }) {
  const on = () => props.on?.() ?? false;
  const color = () => {
    const palette = settings()?.theme;
    return (on() ? palette?.accent : palette?.fg) ?? "#888888";
  };
  return (
    <View
      role="button"
      accessibilityLabel={props.label()}
      onPress={props.onPress}
      class={`flex-1 items-center justify-center gap-0.5 h-full rounded-full active:opacity-60 ${on() ? "bg-primary/15" : ""}`}
    >
      <Icon path={props.icon} color={color} />
      <Text class={`text-[11px] ${on() ? "text-primary font-semibold" : "text-foreground"}`}>{props.label()}</Text>
    </View>
  );
}

/** The bar's height (its class says the same). */
const BAR_HEIGHT = 62;

/** What is done from the room list, in reach of the thumb. */
function BottomBar(props: { onSettings: () => void; onSearch: () => void }) {
  const insets = safeAreaInsets();
  const unreadOnly = () => settings()?.unread_only ?? false;
  // Drawn again when the safe area or the theme changes (a style is
  // read once).
  return () => (
    <View
      class="absolute left-4 right-4 h-[62px] flex-row items-center px-1.5 rounded-full border border-border/60"
      style={{
        bottom: Math.max(insets().bottom, 12) + 4,
        glassEffect: "regular",
        backdropFilter: "blur(20px)",
        // See-through where the system blurs what is behind (iOS), not
        // on the desktop, where it would not.
        backgroundColor: `${settings()?.theme.background ?? "#000000"}${onDesktop() ? "" : "cc"}`,
        boxShadow: [{ x: 0, y: 6, blur: 20, color: "#00000040" }],
      }}
    >
      <BarButton icon={icons.settings} label={() => "Settings"} onPress={props.onSettings} />
      <BarButton
        icon={icons.unread}
        label={() => (unreadOnly() ? "Unread" : "All")}
        on={unreadOnly}
        onPress={() => act("unread_only", { value: !unreadOnly() })}
      />
      <BarButton icon={icons.search} label={() => "Search"} onPress={props.onSearch} />
      {/* Not where every account is in IServ mode: IServ's messenger
          has no new rooms or chats, and one joins by invitation. */}
      {onDesktop() || !accounts().length || accounts().some((account) => account.features.new_chats) ? (
        <BarButton icon={icons.compose} label={() => "New"} onPress={() => void startNew()} />
      ) : null}
    </View>
  );
}

/** Above the list, with several accounts: whose rooms show, and changing it. */
const accountLine = () => (
  <View>
    {() => {
      const shown = settings()?.account_filter;
      const account = shown == null ? undefined : accounts()[shown];
      if (accounts().length < 2) return null;
      return (
        <View role="button" onPress={() => void chooseAccount()} class="flex-row items-center gap-2 px-5 py-2">
          <Text class="flex-1 text-[14px] text-muted-foreground">
            {account ? `Only ${account.own_name ?? account.label}` : `All ${accounts().length} accounts`}
          </Text>
          <Text class="text-[14px] font-semibold text-primary">{account ? "Show all" : "Choose"}</Text>
        </View>
      );
    }}
  </View>
);

export function RoomList(props: { onSettings: () => void; onSearch: () => void }) {
  // A new list when what the rows show changes too (the rooms, their
  // pictures, the settings): nsh 0.8 redraws a row only for a new key
  // (`rowKey`), and its keys are read when the list changes.
  const shown = computed(() => {
    rooms();
    avatars();
    settings();
    return lines().slice();
  });
  const unreadOnly = () => settings()?.unread_only ?? false;
  // The unread view from the bottom up (the preference, the iPhone's):
  // its first chat just above the bar, where the thumb is.
  const insets = safeAreaInsets();
  const bottomUp = () => !onDesktop() && unreadOnly() && settings()?.prefs.unread_from_bottom === true;
  const row = (line: () => Line) => () => {
    const l = line();
    switch (l.row.type) {
      case "room":
        return <RoomRow line={l} />;
      case "account":
        return (
          <WithHeaderMenu
            line={l}
            trigger={
              <View role="button" onPress={() => void chooseAccount()} class="flex-row items-center gap-2 px-5 pt-6 pb-1">
                <View class="w-2 h-2 rounded-full bg-primary" />
                <Text class="text-[20px] font-bold text-foreground">{l.label}</Text>
              </View>
            }
          />
        );
      default:
        return <SectionHeader line={l} />;
    }
  };
  const empty = () => (
    <View class="flex-1 items-center justify-center p-10">
      <Text class="text-muted-foreground text-center">
        {unreadOnly() ? "Nothing unread." : accounts().length ? "No chats yet." : ""}
      </Text>
    </View>
  );
  return (
    <Page
      title="mothrix"
      root
      // The theme's colours, as every other page's bar (the system's
      // own is black in dark mode).
      headerStyle={header()}
      // The moth beside the name, in one row in the bar (a large title
      // would go under it; the desktop's window has the moth as its icon).
      headerTitle={
        <View class="flex-row items-center gap-2">
          {moth() ? <Image src={moth()} style={{ width: 28, height: 28 }} /> : null}
          <Text class="text-[17px] font-semibold text-foreground">mothrix</Text>
        </View>
      }
    >
      <View class="flex-1 bg-background">
      {/* The moth, faded, behind the list, above the bar at the bottom. */}
      <View class="absolute left-0 right-0 items-center" style={{ bottom: 120, pointerEvents: "none" }}>
        {moth() ? <Image src={moth()} style={{ width: 240, height: 240, opacity: 0.07 }} /> : null}
      </View>
      {/* Two lists: which end a list grows from is fixed when it is made. */}
      {() =>
        bottomUp() ? (
          // The list ends above the bar: an inverted list's padding is
          // not at the end the bar covers, so its lowest chat was behind it.
          <View class="flex-1" style={{ paddingBottom: Math.max(insets().bottom, 12) + 4 + BAR_HEIGHT + 6 }}>
            <List
              testID="rooms-from-bottom"
              inverted
              each={fromBottom(shown())}
              class="flex-1"
              estimatedItemSize={64}
              header={accountLine}
              keyExtractor={rowKey}
              empty={empty()}
            >
              {row}
            </List>
          </View>
        ) : (
          <List
            each={shown()}
            class="flex-1"
            contentStyle={{ paddingBottom: 110 }}
            estimatedItemSize={64}
            header={accountLine}
            keyExtractor={rowKey}
            empty={empty()}
          >
            {row}
          </List>
        )
      }
      <BottomBar onSettings={props.onSettings} onSearch={props.onSearch} />
      </View>
    </Page>
  );
}
