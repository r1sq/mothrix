// SPDX-License-Identifier: MPL-2.0
//
// The room list: Rust's lines (sections, folded ones, rooms) as an iOS
// list with a large title, avatars and unread badges.

import { computed, List, Text, View } from "nsh";
import { AlertDialog, Avatar, ContextMenu, NavPage } from "nsh/base";
import { act, accounts, lines, rooms, settings, type Line } from "./bridge";
import { plain, when } from "./format";
import { colorOf } from "./theme";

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

function SectionHeader(props: { line: Line }) {
  const fold = () => {
    if (props.line.target.type === "fold") act("fold", { key: props.line.target.key });
  };
  return (
    <View
      role="button"
      onPress={fold}
      class="flex-row items-center justify-between px-5 pt-5 pb-1.5"
    >
      <Text class="text-[13px] font-semibold tracking-wide text-muted-foreground">
        {props.line.label}
      </Text>
      <View class="flex-row items-center gap-2">
        {() =>
          props.line.folded && (props.line.unread > 0 || props.line.mentions > 0) ? (
            <Badge unread={props.line.unread} mentions={props.line.mentions} />
          ) : null
        }
        <Text class="text-[13px] text-muted-foreground">{props.line.folded ? "›" : "⌄"}</Text>
      </View>
    </View>
  );
}

function RoomRow(props: { line: Line }) {
  const entry = () => {
    const row = props.line.row;
    return row.type === "room" ? rooms()[row.index] : undefined;
  };
  const key = () => (props.line.target.type === "room" ? props.line.target.key : "");
  const hasNews = () => props.line.unread > 0 || props.line.mentions > 0;
  const subtitle = () => {
    const room = entry();
    if (!room) return "";
    if (room.is_invite) return "Invitation";
    const latest = room.latest;
    if (latest) {
      const text = plain(latest.text);
      if (latest.own) return `You: ${text}`;
      // A sender whose profile is not there yet: the name part of the id.
      const sender = latest.sender.startsWith("@") ? latest.sender.slice(1).split(":")[0] : latest.sender;
      return room.is_dm ? text : `${sender}: ${text}`;
    }
    return room.topic || (room.is_dm ? "Direct chat" : "");
  };
  const menu = () => {
    const room = entry();
    return [
      { id: "pin", label: room?.favourite ? "Unpin" : "Pin", icon: room?.favourite ? "pin.slash" : "pin" },
      { id: "read", label: "Mark as read", icon: "checkmark.message", disabled: !hasNews() },
      { id: "low", label: room?.low_priority ? "Not low priority" : "Low priority", icon: "arrow.down.to.line" },
    ];
  };
  const choose = ({ id }: { id: string }) => {
    const room = entry();
    if (!room) return;
    if (id === "pin") act("favourite", { room: room.id, value: !room.favourite });
    if (id === "read") act("mark_read", { room: room.id });
    if (id === "low") act("low_priority", { room: room.id, value: !room.low_priority });
  };
  return (
    <ContextMenu
      items={menu()}
      title={props.line.label}
      onSelect={choose}
      trigger={
        <View
          role="button"
          onPress={() => act("open", { room: key() })}
          class="flex-row items-center gap-3 px-4 pt-2 active:bg-accent"
          style={{ paddingLeft: props.line.indent ? 32 : 16 }}
        >
          <Avatar
            name={props.line.label}
            class="w-[52px] h-[52px] rounded-full"
            fallbackClass="rounded-full items-center justify-center text-[19px] font-semibold text-background"
            fallbackStyle={{ backgroundColor: colorOf(props.line.label) }}
          />
          <View class="flex-1 gap-0.5 border-b border-border/60 pb-2.5 pt-1">
            <View class="flex-row items-center gap-2">
              <Text
                class={`flex-1 line-clamp-1 text-[17px] text-foreground ${hasNews() ? "font-semibold" : "font-medium"}`}
              >
                {props.line.label}
              </Text>
              <Text class={`text-[13px] ${hasNews() ? "text-primary" : "text-muted-foreground"}`}>
                {when(entry()?.latest?.ts_ms ?? 0)}
              </Text>
            </View>
            <View class="flex-row items-center gap-2">
              <Text class="flex-1 line-clamp-2 text-[15px] leading-[19px] text-muted-foreground">
                {subtitle()}
              </Text>
              <Badge unread={props.line.unread} mentions={props.line.mentions} />
            </View>
          </View>
        </View>
      }
    />
  );
}

/** Starting something new: a chat with someone, a room, or joining one;
 * with several accounts, asked for which first. */
async function startNew() {
  const what = await AlertDialog.show({
    presentation: "actionSheet",
    actions: [
      { id: "dm", label: "Chat with someone" },
      { id: "room", label: "New room" },
      { id: "join", label: "Join a room" },
      { id: "cancel", label: "Cancel", role: "cancel" },
    ],
  });
  if (!what.action || what.action === "cancel") return;
  let account = settings()?.account_filter ?? 0;
  const all = accounts();
  if (all.length > 1 && settings()?.account_filter == null) {
    const which = await AlertDialog.show({
      title: "With which account?",
      presentation: "actionSheet",
      actions: [
        ...all.map((a, index) => ({ id: String(index), label: a.own_name ? `${a.own_name} (${a.label})` : a.label })),
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    if (!which.action || which.action === "cancel") return;
    account = Number(which.action);
  }
  const prompts: Record<string, [string, string]> = {
    dm: ["Chat with", "@someone:server"],
    room: ["New room", "Its name"],
    join: ["Join", "#room:server or a link"],
  };
  const [title, placeholder] = prompts[what.action];
  const typed = await AlertDialog.show({
    title,
    input: { placeholder, required: true },
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "ok", label: "OK", role: "default" },
    ],
  });
  const value = typed.value?.trim();
  if (typed.action !== "ok" || !value) return;
  if (what.action === "dm") act("start_dm", { account, user_id: value });
  if (what.action === "room") act("create_room", { account, name: value });
  if (what.action === "join") act("join", { account, target: value });
}

export function RoomList(props: { onSettings: () => void; onSearch: () => void }) {
  // The account lines only matter with several accounts; Rust leaves
  // them out otherwise.
  const shown = computed(() => lines());
  const unreadOnly = () => settings()?.unread_only ?? false;
  return (
    <NavPage
      title="Chats"
      headerLargeTitle
      headerLeft={
        <View role="button" onPress={props.onSettings}>
          <Text class="text-primary">Settings</Text>
        </View>
      }
      ios={{
        headerLeftSymbol: "gearshape",
        headerRightItems: [
          { key: "new", symbol: "square.and.pencil", label: "New chat", onPress: () => void startNew() },
          { key: "search", symbol: "magnifyingglass", label: "Search", onPress: props.onSearch },
          {
            key: "unread",
            symbol: unreadOnly() ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
            label: unreadOnly() ? "All chats" : "Only unread",
            onPress: () => act("unread_only", { value: !unreadOnly() }),
          },
        ],
      }}
      headerRight={
        <View role="button" onPress={() => act("unread_only", { value: !unreadOnly() })}>
          <Text class="text-primary">{unreadOnly() ? "All" : "Unread"}</Text>
        </View>
      }
    >
      <List
        each={shown()}
        class="flex-1 bg-background"
        estimatedItemSize={64}
        keyExtractor={(line, index) => {
          // With what changes the row's look: nsh 0.8 keeps a row's content
          // while its key stays (see Conversation's rowKey).
          const row = line.row;
          const room = row.type === "room" ? rooms()[row.index] : undefined;
          const look = [line.label, line.unread, line.mentions, line.folded, line.indent,
            room?.latest?.ts_ms ?? 0, room?.latest?.text ?? "", room?.favourite, room?.is_invite].join("|");
          return line.target.type === "room" ? `${line.target.key}|${look}` : `${line.target.key}#${index}|${look}`;
        }}
        empty={
          <View class="flex-1 items-center justify-center p-10">
            <Text class="text-muted-foreground text-center">
              {unreadOnly() ? "Nothing unread." : accounts().length ? "No chats yet." : ""}
            </Text>
          </View>
        }
      >
        {(line) => () => {
          const l = line();
          switch (l.row.type) {
            case "room":
              return <RoomRow line={l} />;
            case "account":
              return (
                <View class="flex-row items-center gap-2 px-5 pt-6 pb-1">
                  <View class="w-2 h-2 rounded-full bg-primary" />
                  <Text class="text-[20px] font-bold text-foreground">{l.label}</Text>
                </View>
              );
            default:
              return <SectionHeader line={l} />;
          }
        }}
      </List>
    </NavPage>
  );
}
