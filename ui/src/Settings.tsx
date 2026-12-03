// SPDX-License-Identifier: MPL-2.0
//
// Settings: the accounts (signing in and out), the theme, and the
// switches. Rust keeps every preference; this page only shows and asks.

import { Clipboard, effect, host, Scroll, signal, Text, View, type JSX } from "nsh";
import { AlertDialog, Avatar, Input, NavPage, Switch } from "nsh/base";
import { act, accounts, avatars, recoveryKey, settings, signIn, type Account } from "./bridge";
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
      { id: "picture", label: "Change your picture…" },
      ...(account.verified === false ? [{ id: "verify", label: "Verify this device" }] : []),
      { id: "backup", label: "Set up key backup" },
      { id: "renew", label: "New recovery key" },
      { id: "recover", label: "Enter recovery key…" },
      { id: "cancel", label: "Cancel", role: "cancel" as const },
    ],
  });
  if (answer.action === "picture") void host.call("pickAvatar", { account: index }).catch(() => {});
  if (answer.action === "verify") act("verify_device", { account: index });
  if (answer.action === "backup") act("backup", { account: index, renew: false });
  if (answer.action === "renew") act("backup", { account: index, renew: true });
  if (answer.action === "recover") {
    const entered = await AlertDialog.show({
      title: "Recovery key",
      description: "With it, this device reads the messages from before it was signed in.",
      input: { placeholder: "EsTc 5Sv9 …", required: true },
      actions: [
        { id: "cancel", label: "Cancel", role: "cancel" },
        { id: "ok", label: "Use key", role: "default" },
      ],
    });
    if (entered.action === "ok" && entered.value) act("recover", { account: index, key: entered.value.trim() });
  }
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
            <View role="button" onPress={() => recoveryKey.set(null)} class="flex-1 h-10 rounded-xl bg-primary items-center justify-center">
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

const switches: [string, string][] = [
  ["notifications", "Notifications"],
  ["read_receipts", "Read receipts"],
  ["typing_notices", "Typing notices"],
  ["room_events", "Joins and leaves"],
  ["spaces", "Group rooms by space"],
  ["mixed_list", "Rooms and people together"],
  ["link_previews", "Link previews"],
  ["unread_pinned", "Pinned rooms in the unread view"],
];

const avatarModes: [string, string][] = [
  ["pictures", "Pictures"],
  ["initials", "Initials"],
  ["off", "Nothing"],
];

export function SettingsPage() {
  const adding = signal(false);
  // An account that came while the form was open: it is done.
  let known = accounts().length;
  effect(() => {
    const count = accounts().length;
    if (count > known) adding.set(false);
    known = count;
  });
  const prefs = () => settings()?.prefs;
  const toggle = (key: string) => {
    const current = prefs();
    if (current) act("prefs", { prefs: { ...current, [key]: !current[key] } });
  };
  return (
    <NavPage headerStyle={header()} title="Settings" headerBackTitle="mothrix">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        <NewRecoveryKey />
        <Group title="Accounts" footer="Tap an account for your picture and its keys: verifying this device, key backup, the recovery key.">
          {() =>
            accounts().map((account, index) => (
              <AccountRow account={account} index={index} last={index === accounts().length - 1 && !adding()} />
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
        <Group title="Theme">
          {() =>
            (settings()?.themes ?? []).map((name, index, all) => (
              <Row label={name} onPress={() => act("theme", { name })} last={index === all.length - 1}>
                {settings()?.theme.name === name ? <Text class="text-primary text-[17px]">✓</Text> : null}
              </Row>
            ))
          }
        </Group>
        <Group title="Beside each chat" footer="Pictures: the room's, or in a direct chat the other person's; initials where there is none.">
          {() =>
            avatarModes.map(([mode, label], index) => (
              <Row
                label={label}
                onPress={() => {
                  const current = prefs();
                  if (current) act("prefs", { prefs: { ...current, avatars: mode } });
                }}
                last={index === avatarModes.length - 1}
              >
                {(prefs()?.avatars ?? "pictures") === mode ? <Text class="text-primary text-[17px]">✓</Text> : null}
              </Row>
            ))
          }
        </Group>
        <Group title="Chats">
          {() =>
            switches.map(([key, label], index) => (
              <Row label={label} last={index === switches.length - 1}>
                <Switch
                  checked={!!prefs()?.[key]}
                  onChange={() => toggle(key)}
                  accessibilityLabel={label}
                  hitSlop={8}
                  trackClass="w-[51px] h-[31px] rounded-full p-[2px] bg-muted checked:bg-primary transition-colors duration-200"
                  thumbClass="w-[27px] h-[27px] rounded-full bg-white shadow-sm checked:translate-x-5 transition-transform duration-200"
                />
              </Row>
            ))
          }
        </Group>
        <Group title="Look" footer="The SwiftUI screens of mothrix 0.4, in the terminal's style.">
          <Row label="Classic screens" onPress={() => host.post("classic")} last />
        </Group>
      </Scroll>
    </NavPage>
  );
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
