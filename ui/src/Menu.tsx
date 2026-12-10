// SPDX-License-Identifier: MPL-2.0
//
// A context menu from data: on the iPhone the system's own (nsh draws its
// `items`), on the desktop (GTK, Win32), where `items` are not used, the
// same entries drawn as menu items: a right click opens it. A group with
// `inline` (the quick reactions) is a row of its own.

import { safeAreaInsets, Text, View, type JSX } from "nsh";
import { ContextMenu, MenuItem, MenuSeparator, type MenuButtonItem } from "nsh/base";
import { onDesktop } from "./bridge";
import type { Entry } from "./rows";

export function ItemMenu(props: {
  items: MenuButtonItem[];
  title?: string;
  onSelect: (event: { id: string }) => void;
  trigger: JSX.Element;
}) {
  if (!onDesktop()) {
    return <ContextMenu items={props.items} title={props.title} onSelect={props.onSelect} trigger={props.trigger} />;
  }
  const item = (entry: MenuButtonItem) => (
    <MenuItem
      disabled={entry.disabled}
      destructive={entry.destructive}
      onSelect={() => props.onSelect({ id: entry.id })}
      class="px-3 py-1.5 rounded-md hover:bg-accent focus:bg-accent disabled:opacity-40"
    >
      <Text class={`text-[14px] ${entry.destructive ? "text-destructive" : "text-foreground"}`}>{entry.label}</Text>
    </MenuItem>
  );
  return (
    <ContextMenu
      trigger={props.trigger}
      popupClass="min-w-[220px] rounded-xl border border-border bg-card p-1.5 shadow-lg"
    >
      {props.title ? <Text class="px-3 pt-1 pb-1.5 text-[12px] text-muted-foreground">{props.title}</Text> : null}
      {props.items.map((entry) =>
        entry.items?.length ? (
          <View>
            <View class="flex-row flex-wrap gap-0.5 px-1 py-1">
              {entry.items.map((sub) => (
                <MenuItem onSelect={() => props.onSelect({ id: sub.id })} class="px-1.5 py-1 rounded-md hover:bg-accent focus:bg-accent">
                  <Text class="text-[18px]">{sub.label}</Text>
                </MenuItem>
              ))}
            </View>
            <MenuSeparator class="h-px my-1 bg-border" />
          </View>
        ) : (
          item(entry)
        ),
      )}
    </ContextMenu>
  );
}

/** A message's menu. On the iPhone a sheet drawn here, not the system's
 * menu (whose sections are one entry under the other): what can be done,
 * then the favourite emoji in one row at the bottom, by the thumb, with
 * "+" for all of them. On the desktop the menu of `ItemMenu`. */
export function MessageMenu(props: { items: Entry[]; onSelect: (event: { id: string }) => void; trigger: JSX.Element }) {
  if (onDesktop()) return <ItemMenu items={props.items} onSelect={props.onSelect} trigger={props.trigger} />;
  const reacting = props.items.filter((entry) => entry.for === "react");
  const quick = reacting.flatMap((entry) => (entry.inline ? (entry.items ?? []) : []));
  const more = reacting.filter((entry) => !entry.inline);
  const actions = props.items.filter((entry) => entry.for !== "react");
  const insets = safeAreaInsets();
  return (
    <ContextMenu
      trigger={props.trigger}
      popupClass="rounded-t-3xl bg-card border-t border-border px-2 pt-2"
      popupStyle={{ paddingBottom: Math.max(insets().bottom, 12) + 8 }}
      backdropClass="bg-black/40"
    >
      {actions.map((entry) => (
        <MenuItem
          onSelect={() => props.onSelect({ id: entry.id })}
          class="px-4 py-3 rounded-xl active:bg-accent focus:bg-accent"
        >
          <Text class={`text-[17px] ${entry.destructive ? "text-destructive" : "text-foreground"}`}>{entry.label}</Text>
        </MenuItem>
      ))}
      {quick.length || more.length ? (
        <View>
          {actions.length ? <MenuSeparator class="h-px mx-3 my-1.5 bg-border" /> : null}
          <View class="flex-row items-center justify-between px-2 py-1.5">
            {quick.map((emoji) => (
              <MenuItem
                onSelect={() => props.onSelect({ id: emoji.id })}
                accessibilityLabel={`React with ${emoji.label}`}
                class="w-12 h-12 rounded-full items-center justify-center bg-muted active:bg-accent"
              >
                <Text class="text-[26px]">{emoji.label}</Text>
              </MenuItem>
            ))}
            {more.map((entry) => (
              <MenuItem
                onSelect={() => props.onSelect({ id: entry.id })}
                accessibilityLabel={entry.label}
                class="w-12 h-12 rounded-full items-center justify-center bg-muted active:bg-accent"
              >
                <Text class="text-[24px] text-foreground">+</Text>
              </MenuItem>
            ))}
          </View>
        </View>
      ) : null}
    </ContextMenu>
  );
}
