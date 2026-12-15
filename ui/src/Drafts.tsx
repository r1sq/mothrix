// SPDX-License-Identifier: MPL-2.0
//
// Where something is written and not sent: the drafts Rust keeps, as it
// lists them (`ClientState::draft_rows`, the terminal's `/drafts`): the
// room, its account where there are several, and whether it is a
// thread's. What was written is kept back until it is asked for, and is
// again when the page is made anew. A draft pressed opens its room or
// thread (`open_draft`), whose message box gets it with `opened`.

import { Scroll, signal, Text, View } from "nsh";
import { act, ask, draftList, type Draft } from "./bridge";
import { Page } from "./Page";
import { header } from "./theme";

/** `onDone`: a draft was opened, the page goes. `onShown`: the draft of
 * the conversation that is open was pressed; nothing is opened then, and
 * the pages above that conversation go. */
export function DraftsPage(props: { onDone: () => void; onShown: () => void }) {
  // The drafts as they are when the page is made. Of the conversation
  // open under it, what its message box told Rust last: half a second
  // after the last key.
  ask("list_drafts");
  const texts = signal(false);
  const open = (draft: Draft) => {
    if (draft.shown) return props.onShown();
    props.onDone();
    act("open_draft", { room: draft.room, thread: draft.thread });
  };
  const where = (draft: Draft) => [draft.account, draft.place, draft.shown ? "open now" : ""].filter(Boolean).join(" · ");
  return (
    <Page headerStyle={header()} title="Drafts" headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        {() => {
          const drafts = draftList();
          if (!drafts) return null;
          if (!drafts.length) {
            return <Text class="p-10 text-center text-muted-foreground">Nothing is written and not sent.</Text>;
          }
          return (
            <View>
              <View
                testID="draft-texts"
                role="button"
                onPress={() => texts.set(!texts())}
                class="px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent"
              >
                <Text class="text-[15px] font-semibold text-primary">
                  {texts() ? "Hide what is written" : "Show what is written"}
                </Text>
              </View>
              {drafts.map((draft, index) => (
                <View
                  testID={`draft-${index}`}
                  role="button"
                  onPress={() => open(draft)}
                  class="px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent gap-0.5"
                >
                  <View class="flex-row items-center gap-2">
                    <Text class="flex-1 text-[16px] text-foreground line-clamp-1">{draft.room_name}</Text>
                    {where(draft) ? <Text class="text-[13px] text-muted-foreground">{where(draft)}</Text> : null}
                  </View>
                  {texts() ? <Text class="text-[15px] text-muted-foreground line-clamp-2">{draft.text}</Text> : null}
                </View>
              ))}
            </View>
          );
        }}
      </Scroll>
    </Page>
  );
}
