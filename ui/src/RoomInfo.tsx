// SPDX-License-Identifier: MPL-2.0
//
// A room's info: its name, topic and members, and what can be done to it
// (notifications, pinned messages, inviting, renaming, leaving). Rust
// says what the user may do (`can_*`); this only offers it.

import { effect, Scroll, Text, View } from "nsh";
import { AlertDialog, Avatar } from "nsh/base";
import { act, avatars, pickAvatar, room as roomOf, roomDetails, type RoomMember } from "./bridge";
import { Page } from "./Page";
import { Group, Row } from "./Settings";
import { colorOf, header } from "./theme";

const notifyModes: [string, string][] = [
  ["Default", "As the account's rules say"],
  ["All", "All messages"],
  ["Mentions", "Mentions only"],
  ["Mute", "Muted"],
];

async function ask(title: string, placeholder: string, value = ""): Promise<string | null> {
  const answer = await AlertDialog.show({
    title,
    input: { placeholder, defaultValue: value },
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "ok", label: "OK", role: "default" },
    ],
  });
  return answer.action === "ok" ? (answer.value ?? "").trim() : null;
}

function Member(props: { member: RoomMember; room: string; canKick: boolean; last: boolean }) {
  const choose = async () => {
    const actions = [
      { id: "dm", label: "Message" },
      { id: "verify", label: "Verify" },
      ...(props.canKick ? [{ id: "kick", label: "Remove from room", role: "destructive" as const }] : []),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ];
    const answer = await AlertDialog.show({ title: props.member.name, description: props.member.user_id, presentation: "actionSheet", actions });
    const account = roomOf(props.room)?.account ?? 0;
    if (answer.action === "dm") act("start_dm", { account, user_id: props.member.user_id });
    if (answer.action === "verify") act("verify_user", { user_id: props.member.user_id });
    if (answer.action === "kick") act("kick", { room: props.room, user_id: props.member.user_id });
  };
  return (
    <View
      role="button"
      onPress={choose}
      class={`flex-row items-center gap-3 px-4 py-2 active:bg-accent ${props.last ? "" : "border-b border-border/60"}`}
    >
      <Avatar
        name={props.member.name}
        class="w-9 h-9 rounded-full"
        fallbackClass="rounded-full items-center justify-center text-[14px] font-semibold text-background"
        fallbackStyle={{ backgroundColor: colorOf(props.member.name) }}
      />
      <View class="flex-1">
        <Text class="text-[16px] text-foreground">{props.member.name}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">
          {props.member.user_id}
          {props.member.invited ? " · invited" : ""}
        </Text>
      </View>
      {props.member.role ? <Text class="text-[13px] text-muted-foreground">{props.member.role}</Text> : null}
    </View>
  );
}

export function RoomInfo(props: { room: string; onPinned: () => void; onSearch: () => void; onLeft: () => void }) {
  roomDetails.set(null);
  act("room_details", { room: props.room });
  // This room's only: an answer about the room shown before can come late.
  const shown = () => {
    const details = roomDetails();
    return details?.room_id === props.room ? details : null;
  };
  const entry = () => roomOf(props.room);
  // A rename, a topic or an invitation shows once Rust tells again.
  effect(() => {
    entry()?.name;
  });
  const leave = async () => {
    const answer = await AlertDialog.show({
      title: `Leave ${entry()?.name ?? "this room"}?`,
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "leave", label: "Leave", role: "destructive" },
      ],
    });
    if (answer.action === "leave") {
      act("leave", { room: props.room });
      props.onLeft();
    }
  };
  const again = () => act("room_details", { room: props.room });
  const changePicture = () => pickAvatar({ room: props.room });
  return (
    <Page headerStyle={header()} title="Info" headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        {() => {
          const details = shown();
          const room = entry();
          const name = details?.name || room?.name || "";
          return (
            <View class="items-center gap-2 px-6 pt-6">
              <View role={details?.can_set_avatar ? "button" : undefined} onPress={details?.can_set_avatar ? changePicture : undefined}>
                <Avatar
                  name={name}
                  src={avatars()[props.room]}
                  class="w-24 h-24 rounded-full"
                  imageClass="rounded-full"
                  fallbackClass="rounded-full items-center justify-center text-[36px] font-semibold text-background"
                  fallbackStyle={{ backgroundColor: colorOf(name) }}
                />
              </View>
              <Text class="text-[24px] font-bold text-foreground text-center">{name}</Text>
              {details?.alias ? <Text class="text-[14px] text-muted-foreground">{details.alias}</Text> : null}
              {details?.topic || room?.topic ? (
                <Text class="text-[15px] text-muted-foreground text-center">{details?.topic || room?.topic}</Text>
              ) : null}
              {details ? (
                <Text class="text-[13px] text-muted-foreground">
                  {details.encrypted ? "🔒 encrypted" : "not encrypted"} · {details.members.length} members
                </Text>
              ) : null}
            </View>
          );
        }}
        <Group title="Room">
          <Row label="Pinned messages" onPress={props.onPinned} />
          <Row label="Search in this room" onPress={props.onSearch} />
          {() => (
            <Row
              label="Notifications"
              value={notifyModes.find(([mode]) => mode === entry()?.notify)?.[1] ?? "As the account's rules say"}
              onPress={async () => {
                const answer = await AlertDialog.show({
                  title: "Notifications",
                  presentation: "actionSheet",
                  actions: [
                    ...notifyModes.map(([id, label]) => ({ id, label })),
                    { id: "cancel", label: "Cancel", role: "cancel" as const },
                  ],
                });
                if (answer.action && answer.action !== "cancel") act("notify", { room: props.room, mode: answer.action });
              }}
            />
          )}
          {() =>
            shown()?.can_rename ? (
              <Row
                label="Rename"
                onPress={async () => {
                  const name = await ask("Room name", "Name", entry()?.name ?? "");
                  if (name) {
                    act("rename_room", { room: props.room, name });
                    setTimeout(again, 1500);
                  }
                }}
              />
            ) : null
          }
          {() =>
            shown()?.can_set_avatar ? <Row label="Change picture…" onPress={changePicture} /> : null
          }
          {() =>
            shown()?.can_set_topic ? (
              <Row
                label="Topic"
                onPress={async () => {
                  const topic = await ask("Topic", "What the room is about", shown()?.topic ?? "");
                  if (topic !== null) {
                    act("set_topic", { room: props.room, topic });
                    setTimeout(again, 1500);
                  }
                }}
              />
            ) : null
          }
          <Row label="Leave" danger onPress={leave} last />
        </Group>
        {() => {
          const details = shown();
          if (!details) return null;
          return (
            <Group title={`Members (${details.members.length})`}>
              {details.can_invite ? (
                <Row
                  label="Invite someone"
                  onPress={async () => {
                    const user = await ask("Invite", "@someone:server");
                    if (user) {
                      act("invite", { room: props.room, user_id: user });
                      setTimeout(again, 1500);
                    }
                  }}
                >
                  <Text class="text-primary text-[20px]">+</Text>
                </Row>
              ) : null}
              {details.members.map((member, index) => (
                <Member member={member} room={props.room} canKick={details.can_kick} last={index === details.members.length - 1} />
              ))}
            </Group>
          );
        }}
      </Scroll>
    </Page>
  );
}
