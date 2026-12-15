// SPDX-License-Identifier: MPL-2.0
//
// The open polls one has not voted in, as Rust lists them (core's
// `open_polls`, the terminal's `/polls`): each with its room, its
// account where there are several, its question and its answers' texts,
// newest first. Never who voted or how many: the ballot says what its
// poll lets be known. Rust reads them from what this device has loaded,
// and says so in a line of its own (`scope`), shown under the list. A
// poll pressed opens its room at the poll's message, as a search hit
// (`show_hit`); there one votes.

import { Scroll, Text, View } from "nsh";
import { act, ask, openPolls, type OpenPoll } from "./bridge";
import { when } from "./format";
import { Page } from "./Page";
import { header } from "./theme";

/** `onOpened`: a poll was pressed; the pages above the conversation go
 * (its room opens under them, or is the one open). */
export function OpenPollsPage(props: { onOpened: () => void }) {
  // Asked when the page is made: a poll voted in since is gone the next
  // time. Each account answers for itself, one after the other.
  ask("open_polls");
  const open = (poll: OpenPoll) => {
    act("show_hit", { room: poll.room_id, event_id: poll.event_id });
    props.onOpened();
  };
  const where = (poll: OpenPoll) => [poll.room_name, poll.account].filter(Boolean).join(" · ");
  return (
    <Page headerStyle={header()} title="Open polls" headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        {() => {
          const told = openPolls();
          if (!told) return null;
          return (
            <View>
              {told.polls.length ? null : (
                <Text testID="no-polls" class="p-10 text-center text-muted-foreground">
                  {told.empty}
                </Text>
              )}
              {told.polls.map((poll, index) => (
                <View
                  testID={`poll-${index}`}
                  role="button"
                  onPress={() => open(poll)}
                  class="px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent gap-0.5"
                >
                  <View class="flex-row items-center gap-2">
                    <Text class="flex-1 text-[13px] text-muted-foreground line-clamp-1">{where(poll)}</Text>
                    <Text class="text-[13px] text-muted-foreground">{when(poll.ts_ms)}</Text>
                  </View>
                  <Text class="text-[16px] text-foreground line-clamp-2">{poll.question}</Text>
                  <Text class="text-[14px] text-muted-foreground line-clamp-2">{poll.answers.join(" · ")}</Text>
                </View>
              ))}
              {told.waiting && told.polls.length ? (
                <Text class="px-4 pt-3 text-[13px] text-muted-foreground">Still looking…</Text>
              ) : null}
              <Text testID="polls-scope" class="px-4 pt-4 text-[13px] text-muted-foreground">
                {told.scope}
              </Text>
            </View>
          );
        }}
      </Scroll>
    </Page>
  );
}
