// SPDX-License-Identifier: MPL-2.0
//
// The messages one asked to be reminded of, as Rust lists them (core's
// `reminders`, the terminal's `/reminders`): each with its room, its
// account where there are several, whether it was in a thread and when
// it is due, the due ones first. A reminder holds one line of its
// message; Rust tells them where it has the message loaded. One pressed
// goes to its message (`open_reminder`: its room, its thread, the
// message there); one whose room is not listed or whose account does not
// run says why (`gone`) and opens nothing: it is there to be dismissed.
// Each can be dismissed or put to another time; the times offered are
// Rust's (`remind_choices`), for a new reminder and another time alike,
// and a time of one's own is typed or picked from a calendar and read
// by Rust (`remind_at`): no date is read here. On the iPhone there is
// no page of times: the system's wheels are asked at once (`askWhen`).

import { effect, Scroll, signal, Text, untracked, View } from "nsh";
import { DatePicker, Input, type CalendarEntry, type DatePickerValue } from "nsh/base";
import {
  act,
  ask,
  onDesktop,
  place,
  reminderList,
  remindAt,
  remindChoices,
  remindToday,
  type Reminder,
  type ReminderChoice,
} from "./bridge";
import { platform } from "./platform";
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

/** What a calendar's pick is as the text of the field: its date and
 * time as one would type them ("24.12.2026 15:30" for the calendar's
 * "2026-12-24T15:30"), which Rust reads as it reads typed text. Only
 * the digits are put in another order here; what day that is stays
 * Rust's to say. Null for no pick (a range is never asked for). */
export function pickedText(value: DatePickerValue): string | null {
  if (typeof value !== "string" || !value) return null;
  const parts = /^(\d{4})-(\d{2})-(\d{2})(?:T(\d{2}):(\d{2}))?/.exec(value);
  // A shape the calendar does not give: as it is, for Rust to read.
  if (!parts) return value;
  const [, year, month, day, hour, minute] = parts;
  const date = `${Number(day)}.${Number(month)}.${year}`;
  return hour === undefined ? date : `${date} ${Number(hour)}:${minute}`;
}

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
// Two letters: three wrap in a narrow phone's columns ("Mo" over "n").
const WEEKDAYS = ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"];

/** What each item of the calendar shows: nsh gives a calendar no look
 * and no words. Its colours follow the item's state (`group-…`). */
function calendarItem(entry: CalendarEntry) {
  const words = (text: string, more = "") => (
    <Text
      class={`text-[15px] text-foreground group-selected:text-primary-foreground group-disabled:text-muted-foreground/50 group-data-outside:text-muted-foreground ${more}`}
    >
      {text}
    </Text>
  );
  switch (entry.kind) {
    case "previous":
      return words("‹", "text-[22px]");
    case "next":
      return words("›", "text-[22px]");
    case "monthToggle":
    case "month":
      return words(MONTHS[entry.month - 1] ?? "", "font-semibold");
    case "yearToggle":
    case "year":
      return words(String(entry.year), "font-semibold");
    case "weekday":
      return <Text class="text-[12px] text-muted-foreground">{WEEKDAYS[entry.value] ?? ""}</Text>;
    case "day":
      return words(String(entry.value), "group-data-today:font-bold group-data-today:underline");
  }
}

type Of = { event_id: string; room?: string };
type Place = ReturnType<typeof place>;

/** A time taken for the message `of.event_id`: a new reminder in the
 * conversation it was seen in (`begunIn`), or, with `of.room`, another
 * time for the one that message has. */
function setReminder(of: Of, time: { when: string } | { at: string }, begunIn: Place) {
  if (of.room) act("reschedule_reminder", { room: of.room, event_id: of.event_id, ...time });
  else act("remind", { event_id: of.event_id, ...time }, begunIn);
}

/** Asks when to be reminded of a message (`of`, as `RemindPage` takes
 * it). Where the system has a picker of its own (the iPhone's wheels)
 * that is all there is: its pick is the reminder's time, read by Rust
 * as typed text is, which says what it took or why it took none (a
 * notice); given up, nothing is set. Elsewhere `onPage`: the page of
 * the times. */
export async function askWhen(of: Of, onPage: () => void) {
  // Where the message was seen, whatever is shown once a time is picked.
  const begunIn = untracked(place);
  const picked = await platform().pickDateTime?.(null);
  if (picked === undefined) return onPage();
  const at = picked === null ? null : pickedText(picked);
  if (at !== null) setReminder(of, { at }, begunIn);
}

/** When to be reminded of the message `event_id`: of the conversation
 * shown, or, with `room`, the reminder that message has already, for
 * another time. One of Rust's times is taken with a press. A time of
 * one's own is typed into the field, or picked from the calendar, whose
 * pick goes into the field as text; Rust reads it at each change
 * (`remind_at`) and what it reads shows under the field, or why it reads
 * none, before the button takes it. `onDone`: a time was taken, the page
 * goes. */
export function RemindPage(props: { event_id: string; room?: string; onDone: () => void }) {
  // The times as they are when the page is made.
  ask("remind_choices");
  // Where the message was seen: the reminder is made for that
  // conversation, whatever is shown by the time a time is taken.
  const begunIn = untracked(place);
  const set = (time: { when: string } | { at: string }) => {
    setReminder(props, time, begunIn);
    props.onDone();
  };
  const take = (choice: ReminderChoice) => set({ when: choice.key });
  // The time of one's own, as text: typed, or the calendar's pick.
  const text = signal("");
  // The calendar's pick, while the field holds it: typing gives it up.
  const picked = signal<string | null>(null);
  const open = signal(false);
  effect(() => {
    const now = text();
    untracked(() => ask("remind_at", { text: now }));
  });
  const pick = (value: DatePickerValue) => {
    const at = pickedText(value);
    if (at === null || typeof value !== "string") return;
    // The calendar keeps its own form of it, the field the typed one.
    picked.set(value);
    text.set(at);
  };
  const pickWithSystem = async () => {
    const at = await platform().pickDateTime?.(picked());
    if (at === undefined) open.set(true);
    else if (at !== null) pick(at);
  };
  // Taken only once Rust read it as a time: until then the page stays,
  // and why shows under the field.
  const understood = () => Boolean(remindAt()?.when);
  const takeTyped = () => {
    if (understood()) set({ at: text() });
  };
  const row = "flex-row items-center gap-2 px-4 py-3 border-b border-border/60 active:bg-accent hover:bg-accent";
  const round = "h-10 min-w-10 px-2 rounded-lg items-center justify-center";
  const sheet = onDesktop()
    ? "rounded-xl border border-border bg-background p-3"
    : "rounded-t-2xl border-t border-border bg-background px-4 pt-3 pb-[calc(env(safe-area-inset-bottom)+12px)]";
  return (
    <Page headerStyle={header()} title={props.room ? "Another time" : "Remind me"} headerBackTitle="">
      {/* The field stays above the on-screen keyboard, as the search page's. */}
      <View class="flex-1 bg-background pb-[env(keyboard-inset-height)]">
        <Scroll class="flex-1" contentClass="pb-12" keyboardDismissMode="on-drag" keyboardShouldPersistTaps="handled">
          {() => (
            <View>
              {(remindChoices() ?? []).map((choice) => (
                <View testID={`remind-${choice.key}`} role="button" onPress={() => take(choice)} class={row}>
                  <Text class="flex-1 text-[16px] text-foreground">{choice.label}</Text>
                  <Text class="text-[13px] text-muted-foreground">{choice.when}</Text>
                </View>
              ))}
              <DatePicker
                value={picked()}
                open={open()}
                // A pick keeps the calendar open, for the time under
                // it: "Done" and a press beside it close it.
                onOpenChange={(event) => {
                  if (event.reason === "select") return open.set(true);
                  // Asked to open: the system's own picker where there
                  // is one (the iPhone's wheels), else this calendar.
                  if (event.open && platform().pickDateTime) return void pickWithSystem();
                  open.set(event.open);
                }}
                onChange={(event) => pick(event.value)}
                timePrecision="minute"
                defaultTime="09:00"
                // No day before today, which is Rust's to say, and the
                // calendar opens on its month.
                disabledMatcher={remindToday() ? { before: remindToday() } : null}
                defaultMonth={remindToday()}
                accessibilityLabel="Pick a date and time"
                previousAccessibilityLabel="The month before"
                nextAccessibilityLabel="The next month"
                timeAccessibilityLabel="Time"
                popupClass={sheet}
                backdropClass="bg-black/40"
                contentClass="flex-row justify-center"
                calendarClass="gap-1"
                headerClass="flex-row items-center justify-between pb-1"
                bodyClass="gap-1"
                monthClass="gap-1"
                rowClass="flex-row justify-between gap-1"
                itemClass={`group ${round} active:bg-accent hover:bg-accent selected:bg-primary disabled:opacity-50 focus-visible:border focus-visible:border-primary`}
                renderItem={calendarItem}
                timeClass="flex-row items-center justify-between mt-2 pt-3 border-t border-border/60"
                timeLabel={<Text class="text-[16px] text-foreground">Time</Text>}
                timeFieldClass="flex-row items-center h-10 rounded-xl bg-muted px-2"
                segmentClass="px-1.5 py-1 rounded-md text-[17px] text-foreground focus:bg-accent focus-visible:bg-accent"
                separatorClass="text-[17px] text-muted-foreground"
                trigger={
                  <View testID="remind-pick" role="button" class={row}>
                    <Text class="flex-1 text-[16px] text-foreground">Pick a date and time…</Text>
                    <Text class="text-[13px] text-muted-foreground">{platform().pickDateTime ? "" : "calendar"}</Text>
                  </View>
                }
                footer={
                  <View
                    testID="remind-picked"
                    role="button"
                    onPress={() => open.set(false)}
                    class="mt-3 h-11 rounded-xl items-center justify-center bg-primary"
                  >
                    <Text class="text-[17px] font-semibold text-primary-foreground">Done</Text>
                  </View>
                }
              />
              <View class="gap-2 px-4 pt-4">
                <Text class="text-[13px] font-semibold text-muted-foreground">Date and time</Text>
                <Input
                  testID="remind-at"
                  class="h-11 rounded-xl bg-muted px-3 text-[17px] text-foreground"
                  placeholder="24.12. 15:30"
                  value={text()}
                  autoCapitalize="none"
                  autoCorrect={false}
                  returnKeyType="done"
                  submitBehavior="submit"
                  onChange={({ value }: { value: string }) => {
                    picked.set(null);
                    text.set(value);
                  }}
                  onSubmit={takeTyped}
                />
                {/* What Rust reads it as, or why it reads no time, in its words. */}
                {remindAt()?.when || remindAt()?.why ? (
                  <Text
                    testID="remind-understood"
                    class={`text-[13px] ${remindAt()?.when ? "text-primary font-semibold" : "text-muted-foreground"}`}
                  >
                    {remindAt()?.when || remindAt()?.why}
                  </Text>
                ) : null}
                <View
                  testID="remind-set"
                  role="button"
                  onPress={takeTyped}
                  class={`h-11 rounded-xl items-center justify-center ${understood() ? "bg-primary" : "bg-muted"}`}
                >
                  <Text
                    class={`text-[17px] font-semibold ${understood() ? "text-primary-foreground" : "text-muted-foreground"}`}
                  >
                    Remind me then
                  </Text>
                </View>
              </View>
              <Text class="px-4 pt-4 text-[13px] text-muted-foreground">
                Only you see a reminder, and only on this device.
              </Text>
            </View>
          )}
        </Scroll>
      </View>
    </Page>
  );
}
