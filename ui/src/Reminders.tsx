// SPDX-License-Identifier: MPL-2.0
//
// The messages one asked to be reminded of, as Rust lists them (core's
// `reminders`, the terminal's `/reminders`): each with its room, its
// account where there are several, whether it was in a thread and when
// it is due, the due ones first. A reminder holds no words of its
// message; Rust tells them where it has the message loaded. One pressed
// goes to its message (`open_reminder`: its room, its thread, the
// message there); one whose room is not listed or whose account does not
// run says why (`gone`) and opens nothing: it is there to be dismissed.
// Each can be dismissed or put to another time; the times offered are
// Rust's (`remind_choices`), for a new reminder and another time alike.

import { Scroll, Text, untracked, View } from "nsh";
import { act, ask, place, reminderList, remindChoices, type Reminder, type ReminderChoice } from "./bridge";
import { Page } from "./Page";
import { header } from "./theme";

/** `onOpened`: a reminder's message was gone to; the pages above the
 * conversation go (its room opens under them, or is the one open).
 * `onAgain`: another time is asked for this one. */
export function RemindersPage(props: { onOpened: () => void; onAgain: (reminder: Reminder) => void }) {
  // Asked when the page is made; Rust tells the list again when one of
  // them changed or came due.
  ask("list_reminders");
  const of = (reminder: Reminder) => ({ room: reminder.room, event_id: reminder.event_id });
  const open = (reminder: Reminder) => {
    // Rust opens nothing for one that is gone, and says why: the page stays.
    act("open_reminder", of(reminder));
    if (!reminder.gone) props.onOpened();
  };
  const where = (reminder: Reminder) => [reminder.account, reminder.place, reminder.gone].filter(Boolean).join(" · ");
  const button = "px-3 py-1.5 rounded-lg border border-border active:bg-accent hover:bg-accent";
  return (
    <Page headerStyle={header()} title="Reminders" headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        {() => {
          const reminders = reminderList();
          if (!reminders) return null;
          if (!reminders.length) {
            return (
              <Text testID="no-reminders" class="p-10 text-center text-muted-foreground">
                No reminders. A message's menu has "Remind me".
              </Text>
            );
          }
          return (
            <View>
              {reminders.map((reminder, index) => (
                <View class="px-4 py-3 border-b border-border/60 gap-1.5">
                  <View
                    testID={`reminder-${index}`}
                    role="button"
                    onPress={() => open(reminder)}
                    class="gap-0.5 active:bg-accent hover:bg-accent"
                  >
                    <View class="flex-row items-center gap-2">
                      <Text class="flex-1 text-[16px] text-foreground line-clamp-1">{reminder.room_name || "A chat"}</Text>
                      <Text class={`text-[13px] ${reminder.due ? "text-primary font-semibold" : "text-muted-foreground"}`}>
                        {reminder.when}
                      </Text>
                    </View>
                    {where(reminder) ? <Text class="text-[13px] text-muted-foreground">{where(reminder)}</Text> : null}
                    {reminder.text ? (
                      <Text class="text-[15px] text-muted-foreground line-clamp-2">{reminder.text}</Text>
                    ) : null}
                  </View>
                  <View class="flex-row gap-2">
                    <View
                      testID={`reminder-dismiss-${index}`}
                      role="button"
                      onPress={() => act("dismiss_reminder", of(reminder))}
                      class={button}
                    >
                      <Text class="text-[13px] text-foreground">Dismiss</Text>
                    </View>
                    <View
                      testID={`reminder-again-${index}`}
                      role="button"
                      onPress={() => props.onAgain(reminder)}
                      class={button}
                    >
                      <Text class="text-[13px] text-foreground">Another time</Text>
                    </View>
                  </View>
                </View>
              ))}
            </View>
          );
        }}
      </Scroll>
    </Page>
  );
}

/** When to be reminded of the message `event_id`: of the conversation
 * shown, or, with `room`, the reminder that message has already, for
 * another time. `onDone`: a time was taken, the page goes. */
export function RemindPage(props: { event_id: string; room?: string; onDone: () => void }) {
  // The times as they are when the page is made.
  ask("remind_choices");
  // Where the message was seen: the reminder is made for that
  // conversation, whatever is shown by the time a time is taken.
  const begunIn = untracked(place);
  const take = (choice: ReminderChoice) => {
    if (props.room) act("reschedule_reminder", { room: props.room, event_id: props.event_id, when: choice.key });
    else act("remind", { event_id: props.event_id, when: choice.key }, begunIn);
    props.onDone();
  };
  return (
    <Page headerStyle={header()} title={props.room ? "Another time" : "Remind me"} headerBackTitle="">
      <Scroll class="flex-1 bg-background" contentClass="pb-12">
        {() => (
          <View>
            {(remindChoices() ?? []).map((choice) => (
              <View
                testID={`remind-${choice.key}`}
                role="button"
                onPress={() => take(choice)}
                class="flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent"
              >
                <Text class="flex-1 text-[16px] text-foreground">{choice.label}</Text>
                <Text class="text-[13px] text-muted-foreground">{choice.when}</Text>
              </View>
            ))}
            <Text class="px-4 pt-4 text-[13px] text-muted-foreground">
              Only you see a reminder, and only on this device.
            </Text>
          </View>
        )}
      </Scroll>
    </Page>
  );
}
