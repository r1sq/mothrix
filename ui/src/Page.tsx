// SPDX-License-Identifier: MPL-2.0
//
// A screen's page. On the iPhone nsh's NavPage, whose header the system
// draws. On the desktop (GTK, Win32) nsh draws no header, so the page has
// one of its own: back (where there is something to go back to), the
// title, and what the page puts on the right.

import { signal, Text, View, type JSX } from "nsh";
import { NavPage, type NavPageProps } from "nsh/base";
import { onDesktop } from "./bridge";

/** Going back on the desktop's right side, set by desktop/App.tsx. */
export const desktopBack = signal<(() => void) | null>(null);

/** `root`: a page with nothing to go back to (the room list, beside the rest). */
export function Page(props: NavPageProps & { children?: JSX.Element; root?: boolean }) {
  const { children, root, ...page } = props;
  if (!onDesktop()) return <NavPage {...page}>{children}</NavPage>;
  return (
    <NavPage {...page}>
      <View class="flex-1 bg-background">
        <View class="flex-row items-center gap-3 h-[52px] px-4 border-b border-border">
          {() => {
            const back = root ? null : desktopBack();
            return back ? (
              <View role="button" accessibilityLabel="Back" onPress={back} class="px-2 py-1 rounded-lg active:bg-accent">
                <Text class="text-[20px] text-primary">‹</Text>
              </View>
            ) : null;
          }}
          <Text class="flex-1 text-[17px] font-semibold text-foreground line-clamp-1">{() => props.title ?? ""}</Text>
          {props.headerRight ?? null}
        </View>
        {children}
      </View>
    </NavPage>
  );
}
