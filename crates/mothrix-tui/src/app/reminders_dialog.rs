// SPDX-License-Identifier: MPL-2.0

//! The reminders dialog (`/reminders`, and "Remind me" on a message):
//! the messages to come back to, as core lists them
//! ([`crate::reminders`]): the room, its account where there are
//! several, whether it was in a thread, and when it is due, the due ones
//! first. Enter (or a click on the row under the cursor) goes to the
//! message, `d` dismisses the reminder, `r` puts it to another time. The
//! times offered are core's (`reminders::choices`), for a new reminder
//! and for another time alike.
//!
//! A reminder whose message cannot be gone to (its room is not listed,
//! its account does not run here) opens nothing: it says why, and stays
//! to be dismissed.

use super::*;
use crate::reminders::{Choice, ReminderRow};

/// The reminders dialog: the reminder the cursor is on, and the times to
/// choose from while one is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemindersDialog {
    /// The message whose reminder the cursor is on (its room and id),
    /// not its row: a key does to the reminder the cursor was put on
    /// what it says, also when the list changed meanwhile.
    pub on: Option<(RoomKey, String)>,
    /// A time is being chosen.
    pub choosing: Option<Choosing>,
}

/// Choosing when to be reminded of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choosing {
    /// The conversation the message was chosen in, or the one its
    /// reminder was made in.
    pub of: Conversation,
    pub event_id: String,
    /// The times offered, as they were when it was asked.
    pub choices: Vec<Choice>,
    pub cursor: usize,
    /// Asked from a message ("Remind me"), not from the list: the list
    /// is not shown, and the dialog closes with the choice.
    pub alone: bool,
}

/// The message a row's reminder is of.
fn message(row: &ReminderRow) -> (RoomKey, String) {
    (row.room.clone(), row.event_id.clone())
}

impl App {
    /// The reminders as the list shows them now.
    pub fn reminder_rows(&self) -> Vec<ReminderRow> {
        self.clock.rows(&self.state)
    }

    /// Show the reminders (`/reminders`).
    pub(super) fn open_reminders(&mut self) {
        let rows = self.reminder_rows();
        let Some(first) = rows.first() else {
            self.notice = Some("No reminders.".to_owned());
            return;
        };
        self.overlays.open(RemindersDialog {
            on: Some(message(first)),
            choosing: None,
        });
    }

    /// Ask when to be reminded of the message `event_id` of the
    /// conversation shown ("Remind me" on a message).
    pub(crate) fn remind_of(&mut self, event_id: String) {
        let Some(of) = self.state.conversation() else {
            return;
        };
        self.overlays.open(RemindersDialog {
            on: None,
            choosing: Some(Choosing {
                of,
                event_id,
                choices: self.clock.choices(),
                cursor: 0,
                alone: true,
            }),
        });
    }

    /// The row of the reminders dialog the cursor is on: where its
    /// reminder is among those listed now, if it still is.
    pub fn reminders_cursor(&self) -> Option<usize> {
        let on = self.overlays.get::<RemindersDialog>()?.on.as_ref()?;
        self.reminder_rows()
            .iter()
            .position(|row| message(row) == *on)
    }

    /// The reminder under the cursor, as it is listed now.
    fn reminder_under_cursor(&self) -> Option<ReminderRow> {
        let cursor = self.reminders_cursor()?;
        self.reminder_rows().into_iter().nth(cursor)
    }

    /// Put the reminders dialog's cursor on this row of what it lists now.
    fn reminders_choose(&mut self, row: usize) {
        let on = self.reminder_rows().get(row).map(message);
        if let Some(dialog) = self.overlays.get_mut::<RemindersDialog>() {
            dialog.on = on;
        }
    }

    /// A click on a row: the cursor goes there; on the row it is on
    /// already, its message is gone to.
    pub(super) fn reminder_clicked(
        &mut self,
        room: RoomKey,
        event_id: String,
        commands: &mut Vec<Command>,
    ) {
        let Some(dialog) = self.overlays.get_mut::<RemindersDialog>() else {
            return;
        };
        let on = Some((room, event_id));
        if dialog.on == on {
            self.open_reminder(commands);
        } else {
            dialog.on = on;
        }
    }

    /// Go to the message of the reminder under the cursor: its room, the
    /// thread it was shown in, and there the message, loaded if need be
    /// (`ClientState::open_hit`, and in a thread `enter_thread` and
    /// `jump_to`). Where its room is not listed or its account does not
    /// run, nothing opens, and why is said.
    pub(super) fn open_reminder(&mut self, commands: &mut Vec<Command>) {
        let Some(row) = self.reminder_under_cursor() else {
            return;
        };
        if let Some(why) = self.state.reminder_gone(&row.room) {
            self.notice = Some(format!("Not opened: {why}. d dismisses the reminder."));
            return;
        }
        self.overlays.close::<RemindersDialog>();
        let Some(thread) = row.thread else {
            return self.go_to_message(row.room, row.event_id, commands);
        };
        if self.state.open_room.as_ref() != Some(&row.room) {
            self.open(row.room.clone(), commands);
        }
        // The thread, where the room did open (an invitation only asks).
        if self.state.open_room.as_ref() != Some(&row.room) {
            return;
        }
        self.enter_thread(thread.clone(), commands);
        if self.state.open_thread.as_deref() != Some(thread.as_str()) {
            return;
        }
        // Looked for in the thread, which the account follows by then;
        // asked of it only where the message is not loaded already.
        let reveal = self.state.jump_to(&row.event_id);
        self.try_reveal();
        if self.state.jump().is_some() {
            self.notice = Some("Loading that message…".to_owned());
            commands.push(reveal);
        }
    }

    /// Dismiss the reminder under the cursor; the cursor stays in its
    /// row, and the dialog goes with the last one.
    pub(super) fn dismiss_reminder(&mut self) {
        let Some(at) = self.reminders_cursor() else {
            return;
        };
        let Some(row) = self.reminder_under_cursor() else {
            return;
        };
        self.state.dismiss_reminder(&row.room, &row.event_id);
        self.reminders_changed.push(message(&row));
        let left = self.reminder_rows().len();
        if left == 0 {
            self.overlays.close::<RemindersDialog>();
            self.notice = Some("No reminders left.".to_owned());
        } else {
            // What was said about it (why it did not open) goes with it.
            self.notice = None;
            self.reminders_choose(at.min(left - 1));
        }
    }

    /// Ask for another time for the reminder under the cursor.
    pub(super) fn reschedule_reminder(&mut self) {
        let Some(row) = self.reminder_under_cursor() else {
            return;
        };
        let choices = self.clock.choices();
        if let Some(dialog) = self.overlays.get_mut::<RemindersDialog>() {
            dialog.choosing = Some(Choosing {
                of: Conversation::new(row.room, row.thread),
                event_id: row.event_id,
                choices,
                cursor: 0,
                alone: false,
            });
        }
    }

    /// Take the time in this row of those offered: the reminder is made,
    /// or put to that time.
    pub(super) fn reminder_at(&mut self, choice: usize) {
        let Some(choosing) = self
            .overlays
            .get_mut::<RemindersDialog>()
            .and_then(|dialog| dialog.choosing.take())
        else {
            return;
        };
        let Some(choice) = choosing.choices.get(choice) else {
            // No such row: the question stays.
            if let Some(dialog) = self.overlays.get_mut::<RemindersDialog>() {
                dialog.choosing = Some(choosing);
            }
            return;
        };
        let now = self.clock.secs();
        if choosing.alone {
            self.overlays.close::<RemindersDialog>();
            if self
                .state
                .remind(&choosing.of, &choosing.event_id, choice.due, now)
            {
                self.notice = Some(format!("Reminder: {}. /reminders lists them.", choice.when));
            }
            self.done_with_message();
        } else if self
            .state
            .reschedule_reminder(&choosing.of.room, &choosing.event_id, choice.due)
        {
            self.notice = Some(format!("Reminder: {}.", choice.when));
            self.reminders_changed
                .push((choosing.of.room.clone(), choosing.event_id.clone()));
        }
    }

    /// Say once which reminders came due (the main loop asks at every
    /// round; its timer wakes it for the next one), and tell the desktop
    /// where core says so. Nothing here reads the accounts' stores.
    pub fn tell_reminders(&mut self) {
        let Some(told) = self.state.reminders_told(self.clock.secs()) else {
            return;
        };
        self.notice = Some(format!("{} /reminders lists them.", told.line));
        if let (true, Some(room)) = (told.notify, told.room) {
            self.effects.push(Effect::Notify {
                room,
                title: "Reminder".to_owned(),
                body: told.line,
            });
        }
    }

    pub(super) fn on_reminders_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let Some(dialog) = self.overlays.get_mut::<RemindersDialog>() else {
            return;
        };
        let code = crate::keys::as_arrow(key).code;
        // The times to choose from have the keys while they are asked.
        if let Some(choosing) = dialog.choosing.as_mut() {
            let last = choosing.choices.len().saturating_sub(1);
            match code {
                KeyCode::Esc | KeyCode::Char('q') if choosing.alone => {
                    self.overlays.close::<RemindersDialog>();
                }
                KeyCode::Esc | KeyCode::Char('q') => dialog.choosing = None,
                KeyCode::Up => choosing.cursor = choosing.cursor.saturating_sub(1),
                KeyCode::Down => choosing.cursor = (choosing.cursor + 1).min(last),
                KeyCode::Enter => {
                    let cursor = choosing.cursor;
                    self.reminder_at(cursor);
                }
                KeyCode::Char(digit @ '1'..='9') => {
                    self.reminder_at(digit as usize - '1' as usize);
                }
                _ => {}
            }
            return;
        }
        let cursor = self.reminders_cursor();
        let last = self.reminder_rows().len().saturating_sub(1);
        match code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<RemindersDialog>(),
            // The reminder the cursor was put on, if it is still listed:
            // if it went, no other in its row is opened or dismissed.
            KeyCode::Enter => self.open_reminder(commands),
            KeyCode::Char('d') => self.dismiss_reminder(),
            KeyCode::Char('r') => self.reschedule_reminder(),
            KeyCode::Up => self.reminders_choose(cursor.map_or(0, |row| row.saturating_sub(1))),
            KeyCode::Down => self.reminders_choose(cursor.map_or(0, |row| (row + 1).min(last))),
            KeyCode::Home => self.reminders_choose(0),
            KeyCode::End => self.reminders_choose(last),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::FrontEnd as _;
    use crate::matrix::Update;
    use crate::reminders::{Clock, NOT_LISTED, NOT_SIGNED_IN};
    use crate::{matrix::SyncStatus, model::RoomEntry, theme};
    use chrono::TimeZone as _;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn account(profile: &str) -> Account {
        Account {
            profile: profile.into(),
            label: profile.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: SyncStatus::Online,
            verified: None,
            iserv: false,
        }
    }

    fn room(id: &str, name: &str, account: usize) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: name.into(),
            account,
            ..RoomEntry::default()
        }
    }

    /// A Tuesday afternoon, 14:20, as seconds and as the app's clock.
    fn afternoon() -> chrono::DateTime<chrono::FixedOffset> {
        chrono::FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 15, 14, 20, 0)
            .unwrap()
    }

    /// Seconds before (negative) or after the afternoon.
    fn secs(from_now: i64) -> i64 {
        afternoon().timestamp() + from_now
    }

    /// Two accounts with a room "Lunch" each, and "Attic"; no room open.
    fn app() -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.clock = Clock::At(afternoon());
        app.state.accounts = vec![account("default"), account("work")];
        app.tell(Update::Rooms(vec![
            room("!z", "Lunch", 0),
            room("!a", "Attic", 0),
            room("work/!z", "Lunch", 1),
        ]));
        app
    }

    fn typed(app: &mut App, text: &str) -> Vec<Command> {
        app.focus = Focus::Composer;
        app.composer.set(text);
        app.on_event(key(KeyCode::Enter))
    }

    fn message(event_id: &str, body: &str) -> Item {
        Item {
            key: event_id.into(),
            event_id: event_id.into(),
            body: body.into(),
            ..Item::default()
        }
    }

    /// Open `room` with these messages and select the one `event_id`.
    fn selected(app: &mut App, room: &str, items: Vec<Item>, event_id: &str) {
        let mut commands = Vec::new();
        app.open(RoomKey::from(room), &mut commands);
        app.tell(Update::Timeline {
            room: room.into(),
            items,
        });
        app.select(event_id.to_owned());
    }

    fn kept(app: &App) -> Vec<(String, Option<String>, String, i64)> {
        app.state
            .reminders
            .iter()
            .map(|reminder| {
                (
                    reminder.room.to_string(),
                    reminder.thread.clone(),
                    reminder.event_id.clone(),
                    reminder.due,
                )
            })
            .collect()
    }

    #[test]
    fn a_message_s_key_asks_when_and_the_time_taken_makes_its_one_reminder() {
        let mut app = app();
        selected(&mut app, "!z", vec![message("$1", "bring the cake")], "$1");
        assert!(app.on_event(key(KeyCode::Char('m'))).is_empty());
        let dialog = app.overlays.get::<RemindersDialog>().unwrap();
        let choosing = dialog.choosing.as_ref().unwrap();
        assert!(choosing.alone);
        let labels: Vec<&str> = choosing
            .choices
            .iter()
            .map(|choice| choice.label.as_str())
            .collect();
        assert_eq!(
            labels,
            ["In an hour", "Later today", "Tomorrow morning", "Next week"]
        );
        // Down twice, Enter: tomorrow morning.
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Down));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_empty());
        let tomorrow = secs((24 - 14 + 9) * 3600 - 20 * 60);
        assert_eq!(
            kept(&app),
            [("!z".to_owned(), None, "$1".to_owned(), tomorrow)]
        );
        assert_eq!(
            app.notice.as_deref(),
            Some("Reminder: tomorrow 9:00. /reminders lists them.")
        );
        // Nothing is selected any more, and the state is to be saved.
        assert_eq!(app.selected, None);
        assert!(
            app.take_effects()
                .iter()
                .any(|effect| matches!(effect, Effect::SaveState))
        );
        // Nothing of the message's words is kept.
        let file = serde_json::to_string(&app.state.reminders).unwrap();
        assert!(!file.contains("cake") && !file.contains("Lunch"), "{file}");

        // Again on the same message, by its number: the same reminder,
        // at the other time.
        app.select("$1".to_owned());
        app.on_event(key(KeyCode::Char('m')));
        app.on_event(key(KeyCode::Char('1')));
        assert_eq!(
            kept(&app),
            [("!z".to_owned(), None, "$1".to_owned(), secs(3600))]
        );
        // A number without a row leaves the question; Esc gives it up.
        app.select("$1".to_owned());
        app.on_event(key(KeyCode::Char('m')));
        app.on_event(key(KeyCode::Char('9')));
        assert!(app.overlays.is_open::<RemindersDialog>());
        app.on_event(key(KeyCode::Esc));
        assert!(app.overlays.is_empty());
        assert_eq!(kept(&app).len(), 1);
    }

    #[test]
    fn a_message_in_a_thread_is_remembered_with_its_thread_and_opens_there() {
        let mut app = app();
        selected(&mut app, "!z", vec![message("$root", "the plan")], "$root");
        let mut commands = Vec::new();
        app.enter_thread("$root".into(), &mut commands);
        app.tell(Update::Thread {
            room: "!z".into(),
            root: "$root".into(),
            items: vec![message("$root", "the plan"), message("$reply", "agreed")],
        });
        app.select("$reply".to_owned());
        app.on_event(key(KeyCode::Char('m')));
        app.on_event(key(KeyCode::Char('1')));
        assert_eq!(
            kept(&app),
            [(
                "!z".to_owned(),
                Some("$root".to_owned()),
                "$reply".to_owned(),
                secs(3600)
            )]
        );

        // From another room: the room, the thread in it, and the message
        // looked for there.
        app.open(RoomKey::from("!a"), &mut commands);
        typed(&mut app, "/reminders");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [
                    Command::Open(room),
                    Command::OpenThread { event_id: thread },
                    Command::Reveal { event_id, .. }
                ] if *room == "!z" && thread == "$root" && event_id == "$reply"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());
        assert_eq!(app.state.open_thread.as_deref(), Some("$root"));
        assert_eq!(app.state.jump(), Some("$reply"));
        // Loaded: selected, and no longer looked for.
        app.tell(Update::Thread {
            room: "!z".into(),
            root: "$root".into(),
            items: vec![message("$root", "the plan"), message("$reply", "agreed")],
        });
        app.try_reveal();
        assert_eq!(app.selected.as_deref(), Some("$reply"));

        // From inside that thread: only the message is looked for.
        typed(&mut app, "/reminders");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.selected.as_deref(), Some("$reply"));
        // From the room's own conversation: the thread, then the message.
        app.leave_thread(&mut Vec::new());
        typed(&mut app, "/reminders");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::OpenThread { event_id: thread }, Command::Reveal { event_id, .. }]
                    if thread == "$root" && event_id == "$reply"
            ),
            "{commands:?}"
        );
        // It cannot be loaded: the usual line, and the reminder stays.
        app.tell(Update::Reveal {
            nth: 3,
            event_id: "$reply".into(),
            found: false,
        });
        assert_eq!(
            app.notice.as_deref(),
            Some("That message could not be loaded here.")
        );
        assert_eq!(kept(&app).len(), 1);
    }

    #[test]
    fn the_list_s_keys_open_dismiss_and_put_to_another_time() {
        let mut app = app();
        // Nothing to list says so.
        typed(&mut app, "/reminders");
        assert!(app.overlays.is_empty());
        assert_eq!(app.notice.as_deref(), Some("No reminders."));

        let lunch = RoomKey::from("!z");
        let other = RoomKey::from("work/!z");
        app.state.reminders.set(&other, None, "$w", secs(7200), 1);
        app.state.reminders.set(&lunch, None, "$l", secs(-600), 1);
        app.state
            .reminders
            .set(&RoomKey::from("!a"), None, "$a", secs(-60), 1);
        typed(&mut app, "/reminders");
        // The one due longest first, then by when they are due.
        let whens: Vec<String> = app
            .reminder_rows()
            .into_iter()
            .map(|row| row.when)
            .collect();
        assert_eq!(whens, ["due since 14:10", "due since 14:19", "today 16:20"]);
        assert_eq!(app.reminders_cursor(), Some(0));
        // Down, and no further than the last; Up back.
        for _ in 0..4 {
            app.on_event(key(KeyCode::Down));
        }
        assert_eq!(app.reminders_cursor(), Some(2));
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.reminders_cursor(), Some(1));

        // Another time for the second (Attic's): next week, by Enter on
        // the last of the times. It moves down the list, and the cursor
        // stays on it.
        app.on_event(key(KeyCode::Char('r')));
        let dialog = app.overlays.get::<RemindersDialog>().unwrap();
        assert!(!dialog.choosing.as_ref().unwrap().alone);
        // Esc leads back to the list, not out of it.
        app.on_event(key(KeyCode::Esc));
        assert!(
            app.overlays
                .get::<RemindersDialog>()
                .is_some_and(|dialog| dialog.choosing.is_none())
        );
        app.on_event(key(KeyCode::Char('r')));
        for _ in 0..5 {
            app.on_event(key(KeyCode::Down));
        }
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.notice.as_deref(), Some("Reminder: Mon 9:00."));
        let whens: Vec<String> = app
            .reminder_rows()
            .into_iter()
            .map(|row| row.when)
            .collect();
        assert_eq!(whens, ["due since 14:10", "today 16:20", "Mon 9:00"]);
        assert_eq!(app.reminders_cursor(), Some(2));

        // Dismissed: gone, the cursor on the one now in its row.
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(app.reminder_rows().len(), 2);
        assert_eq!(app.reminders_cursor(), Some(1));
        assert_eq!(app.state.reminders.get(&RoomKey::from("!a"), "$a"), None);

        // Enter: the other account's Lunch, at its message.
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == other && event_id == "$w"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());
        assert_eq!(app.state.open_room.as_ref(), Some(&other));
        // Opening one dismisses nothing.
        assert_eq!(app.state.reminders.len(), 2);

        // The last one dismissed closes the list.
        typed(&mut app, "/reminders");
        app.on_event(key(KeyCode::Char('d')));
        app.on_event(key(KeyCode::Char('d')));
        assert!(app.overlays.is_empty());
        assert_eq!(app.notice.as_deref(), Some("No reminders left."));
        assert!(app.state.reminders.is_empty());
        // What the list changed is told to the state file.
        assert_eq!(app.take_reminders_changed().len(), 4);
    }

    #[test]
    fn a_reminder_whose_room_or_account_is_gone_opens_nothing_and_can_be_dismissed() {
        let mut app = app();
        let attic = RoomKey::from("!a");
        let mut commands = Vec::new();
        app.open(attic.clone(), &mut commands);
        // An account that does not run here, a room that was left on
        // another device, and a room that goes while the list is open.
        app.state
            .reminders
            .set(&RoomKey::from("old/!z"), None, "$o", secs(-300), 1);
        app.state
            .reminders
            .set(&RoomKey::from("!left"), Some("$root"), "$l", secs(-200), 1);
        app.state
            .reminders
            .set(&RoomKey::from("work/!z"), None, "$w", secs(-100), 1);
        typed(&mut app, "/reminders");
        let gone: Vec<String> = app
            .reminder_rows()
            .into_iter()
            .map(|row| row.gone)
            .collect();
        assert_eq!(gone, [NOT_SIGNED_IN, NOT_LISTED, ""]);

        for (down, why) in [(0, NOT_SIGNED_IN), (1, NOT_LISTED)] {
            app.on_event(key(KeyCode::Home));
            for _ in 0..down {
                app.on_event(key(KeyCode::Down));
            }
            let commands = app.on_event(key(KeyCode::Enter));
            assert!(commands.is_empty(), "{commands:?}");
            assert_eq!(
                app.notice,
                Some(format!("Not opened: {why}. d dismisses the reminder."))
            );
            // The list stays, and so does the conversation under it.
            assert!(app.overlays.is_open::<RemindersDialog>());
            assert_eq!(app.state.open_room.as_ref(), Some(&attic));
            assert_eq!(app.state.open_thread, None);
            assert_eq!(app.state.jump(), None);
        }

        // The account of the third signs out while the cursor is on its
        // reminder: the reminder goes with it, and Enter opens no other.
        app.on_event(key(KeyCode::End));
        assert_eq!(app.reminders_cursor(), Some(2));
        app.state.forget_account(1);
        app.state.forget_profile("work");
        assert_eq!(app.reminders_cursor(), None);
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(app.state.reminders.len(), 2);
        assert_eq!(app.state.open_room.as_ref(), Some(&attic));

        // Each of the two is dismissed from here.
        app.on_event(key(KeyCode::Home));
        app.on_event(key(KeyCode::Char('d')));
        app.on_event(key(KeyCode::Char('d')));
        assert!(app.state.reminders.is_empty());
        assert_eq!(
            app.take_reminders_changed(),
            [
                (RoomKey::from("old/!z"), "$o".to_owned()),
                (RoomKey::from("!left"), "$l".to_owned())
            ]
        );
    }

    #[test]
    fn an_invitation_s_reminder_only_asks_and_enters_no_thread() {
        let mut app = app();
        let mut rooms = app.state.rooms.clone();
        rooms[0].is_invite = true;
        app.tell(Update::Rooms(rooms));
        app.state
            .reminders
            .set(&RoomKey::from("!z"), Some("$root"), "$1", secs(-10), 1);
        typed(&mut app, "/reminders");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.state.open_room, None);
        assert_eq!(app.state.open_thread, None);
    }

    #[test]
    fn what_comes_due_is_said_once_and_the_desktop_told_when_nobody_looks() {
        let mut app = app();
        app.state
            .reminders
            .set(&RoomKey::from("!a"), None, "$a", secs(60), 1);
        app.state
            .reminders
            .set(&RoomKey::from("!z"), None, "$z", secs(120), 1);
        app.tell_reminders();
        assert_eq!(app.notice, None);
        // Its minute has come.
        app.clock = Clock::At(afternoon() + chrono::Duration::seconds(60));
        app.tell_reminders();
        assert_eq!(
            app.notice.as_deref(),
            Some("Reminder: a message in Attic. /reminders lists them.")
        );
        // Looking at mothrix: no notification beside the line.
        assert!(app.take_notifications().is_empty());
        // Once: the next round says nothing again.
        app.notice = None;
        app.tell_reminders();
        assert_eq!(app.notice, None);

        // The next one while the terminal does not have the focus.
        app.state.focused = false;
        app.clock = Clock::At(afternoon() + chrono::Duration::seconds(120));
        app.tell_reminders();
        assert_eq!(
            app.notice.as_deref(),
            Some("Reminder: a message in Lunch. /reminders lists them.")
        );
        assert_eq!(app.take_notifications(), ["Reminder"]);
        // Telling is nothing to save.
        assert!(
            !app.take_effects()
                .iter()
                .any(|effect| matches!(effect, Effect::SaveState))
        );

        // At the next start the due ones are said again, together.
        let file = serde_json::to_string(&app.state.reminders).unwrap();
        let mut next = self::app();
        next.clock = app.clock;
        next.restore_reminders(serde_json::from_str(&file).unwrap());
        next.tell_reminders();
        assert_eq!(
            next.notice.as_deref(),
            Some("2 reminders are due. /reminders lists them.")
        );
    }
}
