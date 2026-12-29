// SPDX-License-Identifier: MPL-2.0
//
// A room's info: its name, topic and members, and what can be done to it
// (notifications, pinned messages, inviting, renaming, leaving; members'
// roles, removing, banning and letting back; the room's settings). Rust
// says what the user may do (`can_*`, `roomAdmin`: each person's `can`)
// and what to ask before it (their `ask`); this only offers it.
// After a change (a role, a removal, a ban, a setting, the name, the
// topic, an invitation) Rust sends the room's details again by itself
// (`refresh_details` in matrix.rs), so nothing here asks for them.

import { Scroll, Text, View } from "nsh";
import { AlertDialog, Avatar } from "nsh/base";
import {
  act,
  ask as askRust,
  avatars,
  pickAvatar,
  room as roomOf,
  roomAdmin,
  roomDetails,
  type MemberAct,
  type MemberOffers,
  type RoomMember,
  type SettingsRow,
} from "./bridge";
import { ask as askText } from "./Ask";
import { Page } from "./Page";
import { Group, Row } from "./Settings";
import { avatarStyle, header } from "./theme";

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
async function sure(title: string, description: string | null, label: string): Promise<boolean> {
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

/** True to go on with `act` on a person: asked first where Rust says so. */
async function confirmed(offers: MemberOffers, act: MemberAct): Promise<boolean> {
  const question = offers.ask[act];
  return !question || sure(question.title, question.detail, question.yes);
}

/** Another role for a member, from what Rust offers. */
async function chooseRole(room: string, member: RoomMember, offers: MemberOffers) {
  const answer = await AlertDialog.show({
    title: `${member.name}: ${offers.role}`,
    presentation: "actionSheet",
    actions: [
      ...offers.roles.map((choice) => ({ id: String(choice.level), label: choice.label })),
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  const choice = offers.roles.find((choice) => String(choice.level) === answer.action);
  if (!choice || choice.label === offers.role) return;
  if (choice.warning && !(await sure(`Make ${member.name} ${choice.label}?`, `${choice.warning}.`, "Do it"))) return;
  act("set_role", { room, user_id: member.user_id, level: choice.level });
}

/** A person of the room: a press offers what Rust says may be done to
 * them, and nothing where that is nothing. */
function Member(props: { member: RoomMember; room: string; offers?: MemberOffers; last: boolean }) {
  const choose = async () => {
    const offers = props.offers;
    if (!offers) return;
    const can = offers.can;
    const actions = [
      ...(can.message ? [{ id: "message", label: "Message" }] : []),
      ...(can.verify ? [{ id: "verify", label: "Verify" }] : []),
      ...(can.role && offers.roles.length ? [{ id: "role", label: `Role: ${offers.role}…` }] : []),
      ...(can.remove ? [{ id: "remove", label: "Remove from room", role: "destructive" as const }] : []),
      ...(can.ban ? [{ id: "ban", label: "Ban", role: "destructive" as const }] : []),
    ];
    // Whose room it is, as it is now: by the time the question is
    // answered the room may be gone, and a chat is not begun as another
    // account then.
    const account = roomOf(props.room)?.account;
    if (!actions.length || account === undefined) return;
    const answer = await AlertDialog.show({
      title: props.member.name,
      description: props.member.user_id,
      presentation: "actionSheet",
      actions: [...actions, { id: "cancel", label: "Cancel", role: "cancel" as const }],
    });
    // Left or removed meanwhile: nothing of this is done to its people.
    if (!roomOf(props.room)) return;
    const user_id = props.member.user_id;
    if (answer.action === "message") act("start_dm", { account, user_id });
    if (answer.action === "verify") act("verify_user", { user_id });
    if (answer.action === "role") await chooseRole(props.room, props.member, offers);
    if (answer.action === "remove" && (await confirmed(offers, "remove"))) act("kick", { room: props.room, user_id });
    if (answer.action === "ban" && (await confirmed(offers, "ban"))) act("ban", { room: props.room, user_id });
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
        fallbackStyle={avatarStyle(props.member.name)}
      />
      <View class="flex-1">
        <Text class="text-[16px] text-foreground">{props.member.name}</Text>
        <Text class="text-[12px] text-muted-foreground line-clamp-1">
          {props.member.user_id}
          {props.member.invited ? " · invited" : ""}
        </Text>
      </View>
      {props.offers?.listed ? <Text class="text-[13px] text-muted-foreground">{props.offers.listed}</Text> : null}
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
  };
  const why = () =>
    AlertDialog.show({ title: props.row.label, description: props.row.note, actions: [{ id: "ok", label: "OK", role: "cancel" }] });
  const press = props.row.choices.length ? change : props.row.note ? why : undefined;
  return <Row label={props.row.label} value={props.row.value} onPress={press} last={props.last} />;
}

export function RoomInfo(props: { room: string; onPinned: () => void; onSearch: () => void; onLeft: () => void }) {
  // Answered, and again by itself after each change (with this
  // question's number); an answer to an earlier page's question (the room
  // shown before) is not taken.
  askRust("room_details", { room: props.room });
  const shown = () => roomDetails();
  const entry = () => roomOf(props.room);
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
  const offersOf = (user_id: string) => roomAdmin()?.members.find((offers) => offers.user_id === user_id);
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
                  fallbackDelay={Infinity}
                  class="w-24 h-24 rounded-full"
                  imageClass="rounded-full"
                  fallbackClass="rounded-full items-center justify-center text-[36px] font-semibold text-background"
                  fallbackStyle={avatarStyle(name)}
                />
              </View>
              <Text class="text-[24px] font-bold text-foreground text-center">{name}</Text>
              {details?.alias ? <Text class="text-[14px] text-muted-foreground">{details.alias}</Text> : null}
              {details?.topic || room?.topic ? (
                <Text class="text-[15px] text-muted-foreground text-center">{details?.topic || room?.topic}</Text>
              ) : null}
              {details ? (
                <Text class="text-[13px] text-muted-foreground">
                  {roomAdmin()?.features.encryption ? (details.encrypted ? "🔒 encrypted · " : "not encrypted · ") : ""}
                  {details.members.length} members
                </Text>
              ) : null}
            </View>
          );
        }}
        <Group title="Room">
          <Row label="Pinned messages" onPress={props.onPinned} />
          <Row label="Search in this room" onPress={props.onSearch} />
          {/* Only where its server has it, as Rust says with the details. */}
          {() => !roomAdmin()?.features.room_notify ? null : (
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
                  // The whole name: the room list's is cut to one short line.
                  const name = await ask("Room name", "Name", shown()?.name || entry()?.name || "");
                  if (name) act("rename_room", { room: props.room, name });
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
                  const now = shown()?.topic ?? "";
                  const topic = await ask("Topic", "What the room is about", now);
                  // (Only looked at: nobody is told of a change.)
                  if (topic !== null && topic !== now.trim()) act("set_topic", { room: props.room, topic });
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
                    if (user) act("invite", { room: props.room, user_id: user });
                  }}
                >
                  <Text class="text-primary text-[20px]">+</Text>
                </Row>
              ) : null}
              {details.members.map((member, index) => (
                <Member
                  member={member}
                  room={props.room}
                  offers={offersOf(member.user_id)}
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
                  onPress={async () => {
                    const offers = offersOf(member.user_id);
                    if (offers?.can.let_back && (await confirmed(offers, "let_back"))) {
                      act("unban", { room: props.room, user_id: member.user_id });
                    }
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
