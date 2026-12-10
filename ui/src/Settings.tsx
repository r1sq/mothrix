// SPDX-License-Identifier: MPL-2.0
//
// Settings: the accounts (signing in and out), the own sections, the
// theme, and the preferences. Rust keeps every preference and sends each
// as a row in its words (what it is, means and may become); this page
// only draws the rows and asks.

import { Clipboard, effect, openUrl, Scroll, signal, Text, View, type JSX } from "nsh";
import { AlertDialog, Avatar, Input, Switch } from "nsh/base";
import { act, accounts, apply, askPushers, avatars, installRelease, onDesktop, pickAvatar, problems, recoveryKey, release, settings, signIn, type Account, type PrefRow, type Problem, type SectionRow } from "./bridge";
import { ask } from "./Ask";
import { platform } from "./platform";
import { Page } from "./Page";
import { colorOf, header } from "./theme";

export function Group(props: { title: string; footer?: string; children: JSX.Element }) {
  return (
    <View class="gap-1.5 px-4 pt-6">
      <Text class="px-4 text-[13px] text-muted-foreground">{props.title.toUpperCase()}</Text>
      <View class="rounded-2xl bg-card overflow-hidden">{props.children}</View>
      {props.footer ? <Text class="px-4 text-[13px] text-muted-foreground">{props.footer}</Text> : null}
    </View>
  );
}

export function Row(props: { label: string; value?: string; onPress?: () => void; last?: boolean; danger?: boolean; children?: JSX.Element }) {
  return (
    <View
      role={props.onPress ? "button" : undefined}
      onPress={props.onPress}
      class={`flex-row items-center gap-3 px-4 min-h-[48px] ${props.onPress ? "active:bg-accent" : ""} ${
        props.last ? "" : "border-b border-border/60"
      }`}
    >
      <Text class={`flex-1 text-[17px] ${props.danger ? "text-destructive" : "text-foreground"}`}>{props.label}</Text>
      {props.value ? <Text class="text-[17px] text-muted-foreground">{props.value}</Text> : null}
      {props.children}
    </View>
  );
}

function status(account: Account): string {
  const sync = account.sync;
  if (typeof sync === "object") return `error: ${sync.Error}`;
  return { Online: "online", Connecting: "connecting…", Offline: "offline" }[sync] ?? sync;
}

async function accountActions(account: Account, index: number) {
  const answer = await AlertDialog.show({
    title: account.own_name ?? account.label,
    description: account.user_id,
    presentation: "actionSheet",
    actions: [
      { id: "rename", label: "Rename…" },
      { id: "picture", label: "Change your picture…" },
      ...(account.verified === false ? [{ id: "verify", label: "Verify this device" }] : []),
      { id: "backup", label: "Set up key backup" },
      { id: "renew", label: "New recovery key" },
      { id: "recover", label: "Enter recovery key…" },
      { id: "pushers", label: "Push notifications…" },
      { id: "reset", label: "Reset identity…", role: "destructive" as const },
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (answer.action === "rename") {
    const name = await ask({
      title: "Rename account",
      description: `Its name in the room list and the menus, on this device. Empty: ${account.profile} again.`,
      placeholder: account.profile,
      value: account.label,
      ok: "Rename",
    });
    if (name !== null) act("rename_account", { account: index, name });
  }
  if (answer.action === "pushers") void pushTargets(index);
  if (answer.action === "reset") void resetIdentity(index);
  if (answer.action === "picture") pickAvatar({ account: index });
  if (answer.action === "verify") act("verify_device", { account: index });
  if (answer.action === "backup") act("backup", { account: index, renew: false });
  if (answer.action === "renew") act("backup", { account: index, renew: true });
  if (answer.action === "recover") {
    const key = await ask({
      title: "Recovery key",
      description: "With it, this device reads the messages from before it was signed in.",
      placeholder: "EsTc 5Sv9 …",
      ok: "Use key",
      required: true,
    });
    if (key) act("recover", { account: index, key });
  }
}

/** Where the homeserver sends the account's push notifications: asked
 * of it, listed, and one stopped (an old phone's). */
async function pushTargets(account: number) {
  const told = await askPushers(account);
  if (!told) return;
  const answer = await AlertDialog.show({
    title: "Push notifications",
    description: told.length
      ? "The homeserver sends this account's notifications to these. Choose one to stop it."
      : "The homeserver sends this account's notifications nowhere.",
    presentation: "actionSheet",
    actions: [
      ...told.map((target, at) => ({
        id: String(at),
        label: `${target.device || target.app_id}${target.app ? ` (${target.app})` : ""}${target.this_device ? " · this phone" : ""}`,
      })),
      { id: "cancel", label: told.length ? "Cancel" : "OK", role: "cancel" as const },
    ],
  });
  const chosen = answer.action && answer.action !== "cancel" ? told[Number(answer.action)] : undefined;
  if (!chosen) return;
  const sure = await AlertDialog.show({
    title: `Stop notifications to ${chosen.device || chosen.app_id}?`,
    description: chosen.this_device
      ? "This phone then gets no notifications for this account until the app registers again (at its next start)."
      : "It gets none for this account any more.",
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "stop", label: "Stop", role: "destructive" },
    ],
  });
  if (sure.action === "stop") act("remove_pusher", { account, app_id: chosen.app_id, pushkey: chosen.pushkey });
}

/** A new cross-signing identity: asked first, since every other device
 * and person has to verify again; the server wants the password. */
async function resetIdentity(account: number) {
  const sure = await AlertDialog.show({
    title: "Reset your identity?",
    description:
      "Only when no verified device and no recovery key is left. Your other devices and the people who verified you have to verify again, and messages only an old device could read stay unreadable here.",
    actions: [
      { id: "cancel", label: "Cancel", role: "cancel" },
      { id: "reset", label: "Reset", role: "destructive" },
    ],
  });
  if (sure.action !== "reset") return;
  const password = await ask({
    title: "Your password",
    description: "The homeserver asks for it to replace your identity.",
    placeholder: "Password",
    ok: "Reset",
    required: true,
    secret: true,
  });
  if (password) act("reset_identity", { account, password });
}

/** A recovery key just made: shown until the user says it is kept. */
function NewRecoveryKey() {
  return () => {
    const key = recoveryKey();
    if (!key) return null;
    return (
      <Group title="Your new recovery key" footer="Keep it somewhere safe: with it, any new device reads your old messages.">
        <View class="p-4 gap-3">
          <Text class="font-mono text-[17px] text-foreground select-text">{key}</Text>
          <View class="flex-row gap-3">
            <View role="button" onPress={() => void Clipboard.writeText(key)} class="flex-1 h-10 rounded-xl bg-muted items-center justify-center">
              <Text class="text-foreground">Copy</Text>
            </View>
            <View role="button" onPress={() => apply({ type: "key_kept" })} class="flex-1 h-10 rounded-xl bg-primary items-center justify-center">
              <Text class="font-semibold text-primary-foreground">I kept it</Text>
            </View>
          </View>
        </View>
      </Group>
    );
  };
}

function AccountRow(props: { account: Account; index: number; last: boolean }) {
  const signOut = async () => {
    const answer = await AlertDialog.show({
      title: `Sign out of ${props.account.label}?`,
      description: "This phone forgets the account and its keys. Keep a recovery key to read old messages again.",
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "out", label: "Sign out", role: "destructive" },
      ],
    });
    if (answer?.action === "out") act("sign_out", { account: props.index });
  };
  return (
    <View
      role="button"
      onPress={() => void accountActions(props.account, props.index)}
      class={`flex-row items-center gap-3 px-4 py-2.5 active:bg-accent ${props.last ? "" : "border-b border-border/60"}`}
    >
      {() => (
        <Avatar
          name={props.account.own_name ?? props.account.label}
          src={avatars()[props.account.user_id]}
          class="w-10 h-10 rounded-full"
          imageClass="rounded-full"
          fallbackClass="rounded-full items-center justify-center text-[16px] font-semibold text-background"
          fallbackStyle={{ backgroundColor: colorOf(props.account.user_id) }}
        />
      )}
      <View class="flex-1">
        <Text class="text-[17px] text-foreground">{props.account.own_name ?? props.account.label}</Text>
        <Text class="text-[13px] text-muted-foreground line-clamp-1">
          {props.account.own_name ? `${props.account.label} · ` : ""}
          {props.account.user_id} · {status(props.account)}
          {props.account.verified === false ? " · not verified" : ""}
        </Text>
      </View>
      <View role="button" onPress={signOut} class="px-2 py-1">
        <Text class="text-[15px] text-destructive">Sign out</Text>
      </View>
    </View>
  );
}

/** An account on this phone that did not start: why, and removing it. */
function ProblemRow(props: { problem: Problem; last: boolean }) {
  const remove = async () => {
    const answer = await AlertDialog.show({
      title: `Remove ${props.problem.profile}?`,
      description: "This phone forgets the account and its keys, and signs the device out where the server can be told.",
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "remove", label: "Remove", role: "destructive" },
      ],
    });
    if (answer.action === "remove") act("remove_account", { profile: props.problem.profile });
  };
  return (
    <View class={`flex-row items-center gap-3 px-4 py-2.5 ${props.last ? "" : "border-b border-border/60"}`}>
      <Text class="flex-1 text-[14px] text-destructive">{props.problem.text}</Text>
      <View role="button" onPress={remove} class="px-2 py-1">
        <Text class="text-[15px] text-destructive">Remove</Text>
      </View>
    </View>
  );
}

/** One own section: kept in the unread view or not (a subsection listed
 * with its parent has nothing of its own to change), moved among its
 * siblings, renamed, removed. What is offered is the row's. */
async function sectionActions(row: SectionRow) {
  const name = row.name;
  const answer = await AlertDialog.show({
    title: name,
    description: row.unread === "inherited" ? "In the unread view with its section." : null,
    presentation: "actionSheet",
    actions: [
      ...(row.unread === "picked" ? [{ id: "unread", label: "Not in the unread view" }] : []),
      ...(row.unread === "no" ? [{ id: "unread", label: "Also in the unread view" }] : []),
      ...(row.up ? [{ id: "up", label: "Move up" }] : []),
      ...(row.down ? [{ id: "down", label: "Move down" }] : []),
      { id: "rename", label: "Rename…" },
      { id: "remove", label: "Remove", role: "destructive" as const },
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  // This section alone: Rust keeps the others as they are now.
  if (answer.action === "unread") act("keep_section_unread", { name, keep: row.unread === "no" });
  if (answer.action === "up") act("move_section", { name, down: false });
  if (answer.action === "down") act("move_section", { name, down: true });
  if (answer.action === "rename") {
    const to = await ask({ title: "Rename section", placeholder: "Its name", value: name, ok: "Rename", required: true });
    if (to && to !== name) act("rename_section", { from: name, to });
  }
  if (answer.action === "remove") {
    const sure = await AlertDialog.show({
      title: `Remove ${name}?`,
      description: "Its rooms go back to where they were listed before.",
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "remove", label: "Remove", role: "destructive" },
      ],
    });
    if (sure.action === "remove") act("remove_section", { name });
  }
}

export function AddAccount() {
  const server = signal("");
  const user = signal("");
  const password = signal("");
  const field = "h-11 rounded-xl bg-muted px-3 text-[17px] text-foreground";
  const submit = () =>
    act("sign_in", { server: server().trim(), user: user().trim(), password: password(), name: "" });
  return (
    <View class="gap-2 p-4">
      <Input class={field} placeholder="Server or @you:server" value={server()} autoCapitalize="none" autoCorrect={false}
        keyboardType="url" onChange={({ value }: { value: string }) => server.set(value)} />
      <Input class={field} placeholder="User (if not in the address)" value={user()} autoCapitalize="none" autoCorrect={false}
        autoComplete="username" onChange={({ value }: { value: string }) => user.set(value)} />
      <Input class={field} placeholder="Password" masked value={password()} autoComplete="current-password"
        returnKeyType="go" onSubmit={submit} onChange={({ value }: { value: string }) => password.set(value)} />
      <View role="button" onPress={submit} class={`h-11 rounded-xl items-center justify-center ${signIn().busy ? "bg-muted" : "bg-primary"}`}>
        <Text class={`text-[17px] font-semibold ${signIn().busy ? "text-muted-foreground" : "text-primary-foreground"}`}>
          {signIn().busy ? "Signing in…" : "Sign in"}
        </Text>
      </View>
      {() => (signIn().error ? <Text class="text-[13px] text-destructive">{signIn().error}</Text> : null)}
      {() => signIn().lines.map((line) => <Text class="text-[13px] text-muted-foreground">{line}</Text>)}
    </View>
  );
}

/** A row's change: its key, and a value it offers (a choice's, a
 * switch's other side, the text typed). */
function setPref(row: PrefRow, value: unknown) {
  act("set_pref", { name: row.key, value });
}

/** What a press on a row does: a choice picked from a sheet, a text
 * typed in the dialog the screens draw. A switch has its own. */
async function changePref(row: PrefRow) {
  if (row.kind === "choice") {
    const answer = await AlertDialog.show({
      title: row.label,
      description: row.note,
      presentation: "actionSheet",
      actions: [
        ...row.choices.map((choice, at) => ({ id: String(at), label: `${choice.current ? "✓ " : ""}${choice.label}` })),
        { id: "cancel", label: "Cancel", role: "cancel" as const },
      ],
    });
    const choice = answer.action && answer.action !== "cancel" ? row.choices[Number(answer.action)] : undefined;
    if (choice && !choice.current) setPref(row, choice.value);
  }
  if (row.kind === "text") {
    const typed = await ask({
      title: row.label,
      description: row.note ?? undefined,
      placeholder: row.placeholder,
      value: row.text,
      secret: row.secret,
    });
    if (typed !== null) setPref(row, typed);
  }
}

/** One preference as Rust sent it: its label, what it is now, and its
 * note under them. */
function PrefRowView(props: { row: PrefRow; last: boolean }) {
  const row = props.row;
  return (
    <View
      role={row.kind === "switch" ? undefined : "button"}
      onPress={row.kind === "switch" ? undefined : () => void changePref(row)}
      class={`gap-0.5 px-4 py-2.5 min-h-[48px] justify-center ${row.kind === "switch" ? "" : "active:bg-accent"} ${
        props.last ? "" : "border-b border-border/60"
      }`}
    >
      <View class="flex-row items-center gap-3">
        <Text class="flex-1 text-[17px] text-foreground">{row.label}</Text>
        {row.kind === "switch" ? (
          <Switch
            checked={row.on}
            onChange={() => setPref(row, !row.on)}
            accessibilityLabel={row.label}
            hitSlop={8}
            trackClass="w-[51px] h-[31px] rounded-full p-[2px] bg-muted checked:bg-primary transition-colors duration-200"
            thumbClass="w-[27px] h-[27px] rounded-full bg-white shadow-sm checked:translate-x-5 transition-transform duration-200"
          />
        ) : (
          <Text class="text-[17px] text-muted-foreground line-clamp-1">{row.value}</Text>
        )}
      </View>
      {row.kind === "switch" ? <Text class="text-[13px] text-muted-foreground">{row.value}</Text> : null}
      {row.note ? <Text class="text-[13px] text-muted-foreground">{row.note}</Text> : null}
    </View>
  );
}

/** The rows of a group, in Rust's order, under its heading. */
function groups(rows: PrefRow[]): [string, PrefRow[]][] {
  const all: [string, PrefRow[]][] = [];
  for (const row of rows) {
    const group = all.find(([title]) => title === row.group);
    if (group) group[1].push(row);
    else all.push([row.group, [row]]);
  }
  return all;
}

export function SettingsPage() {
  const adding = signal(false);
  // An account that came while the form was open: it is done.
  let known = accounts().length;
  effect(() => {
    const count = accounts().length;
    if (count > known) adding.set(false);
    known = count;
  });
  return (
    <Page headerStyle={header()} title="Settings" headerBackTitle="mothrix">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        <NewRecoveryKey />
        <Update />
        <Group title="Accounts" footer={`${onDesktop() ? "Click" : "Tap"} an account for your picture and its keys: verifying this device, key backup, the recovery key.`}>
          {() =>
            accounts().map((account, index) => (
              <AccountRow account={account} index={index} last={index === accounts().length - 1 && !adding()} />
            ))
          }
          {() =>
            problems().map((problem, index) => (
              <ProblemRow problem={problem} last={false} />
            ))
          }
          {() =>
            adding() ? (
              <AddAccount />
            ) : (
              <Row label="Add account" onPress={() => adding.set(true)} last>
                <Text class="text-primary text-[20px]">+</Text>
              </Row>
            )
          }
        </Group>
        {() => {
          const sections = settings()?.section_rows ?? [];
          if (!sections.length) return null;
          return (
            <Group title="Own sections" footer={`● also in the unread view (dim: with its section). Rooms go into a section from their menu in the list (${onDesktop() ? "right click" : "long press"}).`}>
              {sections.map((row, index) => (
                <Row
                  label={`${row.depth ? "└ " : ""}${row.label}`}
                  onPress={() => void sectionActions(row)}
                  last={index === sections.length - 1}
                >
                  {row.unread === "no" ? null : (
                    <Text class={`text-[15px] ${row.unread === "picked" ? "text-primary" : "text-muted-foreground"}`}>●</Text>
                  )}
                  <Text class="text-muted-foreground text-[17px]">›</Text>
                </Row>
              ))}
            </Group>
          );
        }}
        <Group title="Theme">
          {() =>
            (settings()?.themes ?? []).map((name, index, all) => (
              <Row label={name} onPress={() => act("theme", { name })} last={index === all.length - 1}>
                {settings()?.theme.name === name ? <Text class="text-primary text-[17px]">✓</Text> : null}
              </Row>
            ))
          }
        </Group>
        {() =>
          groups(settings()?.rows ?? []).map(([title, rows]) => (
            <Group title={title}>
              {rows.map((row, index) => (
                <PrefRowView row={row} last={index === rows.length - 1} />
              ))}
            </Group>
          ))
        }
        {() => {
          const shortcuts = onDesktop() ? (settings()?.shortcuts ?? []) : [];
          if (!shortcuts.length) return null;
          return (
            <Group
              title="Shortcuts"
              footer="The terminal's keys. Changed in its settings (Keys) or under [keys] in config.toml, for both; from the next start here."
            >
              {shortcuts.map((shortcut, at) => (
                <Row
                  label={shortcut.does}
                  value={shortcut.labels.join("  ") || "none"}
                  last={at === shortcuts.length - 1}
                />
              ))}
            </Group>
          );
        }}
        {onDesktop() ? null : (
          <Group title="Look" footer="The SwiftUI screens of mothrix 0.4, in the terminal's style.">
            <Row label="Classic screens" onPress={() => platform().classic?.()} last />
          </Group>
        )}
      </Scroll>
    </Page>
  );
}

/** A newer release of the desktop GUI, and installing it. */
function Update() {
  return () => {
    const newer = release();
    if (!newer || !onDesktop()) return null;
    const label = newer.installed
      ? `${newer.version} is installed`
      : newer.step ?? (newer.installable ? `Install ${newer.version}` : `${newer.version} is out`);
    const footer = newer.installed
      ? "It runs from the next start: close mothrix and start it again."
      : newer.error
        ? `Not updated: ${newer.error}`
        : "The release is checked against its signature before it takes this one's place.";
    const busy = newer.installed || newer.step !== null || !newer.installable;
    return (
      <Group title="Update" footer={footer}>
        <Row label={label} onPress={busy ? undefined : installRelease} />
        <Row label="What is new" onPress={() => openUrl(newer.page)} last>
          <Text class="text-muted-foreground text-[17px]">›</Text>
        </Row>
      </Group>
    );
  };
}

/** The first screen on a phone without an account. */
export function Welcome() {
  return (
    <Scroll class="flex-1 bg-background" contentClass="pt-[calc(env(safe-area-inset-top)+48px)] pb-12">
      <View class="items-center gap-2 px-8 pb-4">
        <Text class="text-[40px] font-bold text-primary">mothrix</Text>
        <Text class="text-[16px] text-muted-foreground text-center">
          A Matrix client. Sign in with your server's address and your account.
        </Text>
      </View>
      <View class="mx-4 rounded-2xl bg-card overflow-hidden">
        <AddAccount />
      </View>
    </Scroll>
  );
}
