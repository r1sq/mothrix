// SPDX-License-Identifier: MPL-2.0
//
// A room's info: its name, topic and members, and what can be done to it
// (notifications, pinned messages, inviting, renaming, leaving; members'
// roles, removing, banning and letting back; the room's settings). Rust
// says what the user may do (`can_*`, `roomAdmin`); this only offers it.

import { effect, Scroll, Text, View } from "nsh";
import { AlertDialog, Avatar } from "nsh/base";
import {
  act,
  avatars,
  pickAvatar,
  room as roomOf,
  roomAdmin,
  roomDetails,
  type MemberRole,
  type RoomMember,
  type SettingsRow,
} from "./bridge";
import { ask as askText } from "./Ask";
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
  return askText({ title, placeholder, value });
}

/** Ask once more before what cannot be undone; true to go on. */
async function sure(title: string, description: string, label: string): Promise<boolean> {
  const answer = await AlertDialog.show({
    title,
    description,
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "ok", label, role: "destructive" },
    ],
  });
  return answer.action === "ok";
}

/** Ask the room's details again, once the server had time to change them. */
function again(room: string) {
  setTimeout(() => act("room_details", { room }), 1500);
}

/** Another role for a member, from what Rust offers. */
async function chooseRole(room: string, member: RoomMember, role: MemberRole) {
  const answer = await AlertDialog.show({
    title: `${member.name}: ${role.role}`,
    presentation: "actionSheet",
    actions: [
      ...role.roles.map((choice) => ({ id: String(choice.level), label: choice.label })),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  const choice = role.roles.find((choice) => String(choice.level) === answer.action);
  if (!choice || choice.label === role.role) return;
  if (choice.warning && !(await sure(`Make ${member.name} ${choice.label}?`, `${choice.warning}.`, "Do it"))) return;
  act("set_role", { room, user_id: member.user_id, level: choice.level });
  again(room);
}

function Member(props: { member: RoomMember; room: string; canKick: boolean; canBan: boolean; role?: MemberRole; last: boolean }) {
  const choose = async () => {
    const role = props.role;
    const actions = [
      { id: "dm", label: "Message" },
      { id: "verify", label: "Verify" },
      ...(role && role.roles.length ? [{ id: "role", label: `Role: ${role.role}…` }] : []),
      ...(props.canKick ? [{ id: "kick", label: "Remove from room", role: "destructive" as const }] : []),
      ...(props.canBan ? [{ id: "ban", label: "Ban", role: "destructive" as const }] : []),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ];
    const answer = await AlertDialog.show({ title: props.member.name, description: props.member.user_id, presentation: "actionSheet", actions });
    const account = roomOf(props.room)?.account ?? 0;
    const user_id = props.member.user_id;
    if (answer.action === "dm") act("start_dm", { account, user_id });
    if (answer.action === "verify") act("verify_user", { user_id });
    if (answer.action === "role" && role) await chooseRole(props.room, props.member, role);
    if (answer.action === "kick") {
      act("kick", { room: props.room, user_id });
      again(props.room);
    }
    if (answer.action === "ban" && (await sure(`Ban ${props.member.name}?`, "They are removed and cannot come back until let back in.", "Ban"))) {
      act("ban", { room: props.room, user_id });
      again(props.room);
    }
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

/** A row of the room's settings: a press offers its choices, with what
 * Rust says of the row and of each choice, and asks once more only where
 * Rust says so. A row that cannot be changed says why, where Rust does. */
function Setting(props: { room: string; row: SettingsRow; last: boolean }) {
  const change = async () => {
    const row = props.row;
    const said = [
      ...(row.note ? [row.note] : []),
      ...row.choices.flatMap((choice) => (choice.warning ? [`${choice.label}: ${choice.warning}`] : [])),
    ];
    const answer = await AlertDialog.show({
      title: row.label,
      description: said.length ? said.join("\n") : null,
      presentation: "actionSheet",
      actions: [
        ...row.choices.map((choice) => ({ id: choice.value, label: choice.label })),
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    const choice = row.choices.find((choice) => choice.value === answer.action);
    if (!choice || choice.current) return;
    if (choice.ask && !(await sure(`${row.label}: ${choice.label}?`, choice.warning ?? "", "Do it"))) return;
    act("set_room_setting", { room: props.room, key: row.key, value: choice.value });
    again(props.room);
  };
  const why = () =>
    AlertDialog.show({ title: props.row.label, description: props.row.note, actions: [{ id: "ok", label: "OK", role: "cancel" }] });
  const press = props.row.choices.length ? change : props.row.note ? why : undefined;
  return <Row label={props.row.label} value={props.row.value} onPress={press} last={props.last} />;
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
  roomAdmin.set(null);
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
                <Member
                  member={member}
                  room={props.room}
                  canKick={details.can_kick}
                  canBan={details.can_ban}
                  role={roomAdmin()?.roles.find((role) => role.user_id === member.user_id)}
                  last={index === details.members.length - 1}
                />
              ))}
            </Group>
          );
        }}
        {() => {
          const banned = shown() ? roomAdmin()?.banned ?? [] : [];
          if (!banned.length) return null;
          return (
            <Group title={`Banned (${banned.length})`} footer="A press lets them back: they may join again.">
              {banned.map((member, index) => (
                <Row
                  label={member.name || member.user_id}
                  value="let back"
                  onPress={() => {
                    act("unban", { room: props.room, user_id: member.user_id });
                    again();
                  }}
                  last={index === banned.length - 1}
                />
              ))}
            </Group>
          );
        }}
        {() => {
          const rows = shown() ? roomAdmin()?.settings ?? [] : [];
          if (!rows.length) return null;
          return (
            <Group title="Settings" footer="Who may join, who can read the history, encryption, and which role may do what. What you may not change is shown as it is.">
              {rows.map((row, index) => (
                <Setting room={props.room} row={row} last={index === rows.length - 1} />
              ))}
            </Group>
          );
        }}
      </Scroll>
    </Page>
  );
}
