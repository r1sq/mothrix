// SPDX-License-Identifier: MPL-2.0
//
// A context menu from data: on the iPhone the system's own (nsh draws its
// `items`), on the desktop (GTK, Win32), where `items` are not used, the
// same entries drawn as menu items: a right click opens it. A group with
// `inline` (the quick reactions) is a row of its own.

import { Text, View, type JSX } from "nsh";
import { ContextMenu, MenuItem, MenuSeparator, type MenuButtonItem } from "nsh/base";
import { onDesktop } from "./bridge";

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
