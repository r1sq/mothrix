// SPDX-License-Identifier: MPL-2.0

//! The polls dialog (`/polls`): the open polls the accounts shown have
//! not voted in, among what this device has loaded, as core lists them
//! ([`crate::open_polls`]): the room, its account where there are
//! several, and the question. Asked when it is opened
//! ([`Command::OpenPolls`]), and not again while it is open. Enter (or a
//! click) opens the room at the poll's message, the way a search hit is
//! opened ([`App::go_to_message`]): the ballot is there.

use super::*;
use crate::model::OpenPoll;

/// The polls dialog: what was found, and the poll the cursor is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PollsDialog {
    /// Newest first, over all accounts asked.
    pub polls: Vec<OpenPoll>,
    /// Not every account asked has answered yet.
    pub waiting: bool,
    /// The poll the cursor is on (its room and message), not its row:
    /// the list is told again with each account that answers, and the
    /// cursor stays on what it was put on.
    pub on: Option<(RoomKey, String)>,
}

impl PollsDialog {
    /// The row the cursor is on; the first where its poll is not listed.
    pub fn cursor(&self) -> usize {
        self.on
            .as_ref()
            .and_then(|(room, event_id)| {
                self.polls
                    .iter()
                    .position(|poll| poll.room == *room && poll.event_id == *event_id)
            })
            .unwrap_or(0)
    }

    /// Put the cursor on this row.
    fn choose(&mut self, row: usize) {
        self.on = self
            .polls
            .get(row)
            .map(|poll| (poll.room.clone(), poll.event_id.clone()));
    }
}

impl App {
    /// Show the open polls that wait for a vote (`/polls`), and ask the
    /// accounts for them.
    pub(super) fn open_polls(&mut self, commands: &mut Vec<Command>) {
        self.overlays.open(PollsDialog {
            waiting: true,
            ..PollsDialog::default()
        });
        commands.push(Command::OpenPolls { nth: 0 });
    }

    /// What the accounts found, so far or in all.
    pub(super) fn on_open_polls(&mut self, polls: Vec<OpenPoll>, waiting: bool) {
        if let Some(dialog) = self.overlays.get_mut::<PollsDialog>() {
            dialog.polls = polls;
            dialog.waiting = waiting;
            // Still on its poll, or on the first.
            let row = dialog.cursor();
            dialog.choose(row);
        }
    }

    /// Open the room of a poll listed, at the poll's message.
    pub(super) fn open_poll(
        &mut self,
        room: RoomKey,
        event_id: String,
        commands: &mut Vec<Command>,
    ) {
        if self.overlays.take::<PollsDialog>().is_none() {
            return;
        }
        self.go_to_message(room, event_id, commands);
    }

    pub(super) fn on_polls_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let Some(dialog) = self.overlays.get_mut::<PollsDialog>() else {
            return;
        };
        let cursor = dialog.cursor();
        let last = dialog.polls.len().saturating_sub(1);
        match crate::keys::as_arrow(key).code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<PollsDialog>(),
            KeyCode::Enter => {
                if let Some(poll) = dialog.polls.get(cursor) {
                    let (room, event_id) = (poll.room.clone(), poll.event_id.clone());
                    self.open_poll(room, event_id, commands);
                }
            }
            KeyCode::Up => dialog.choose(cursor.saturating_sub(1)),
            KeyCode::Down => dialog.choose((cursor + 1).min(last)),
            KeyCode::PageUp => dialog.choose(cursor.saturating_sub(10)),
            KeyCode::PageDown => dialog.choose((cursor + 10).min(last)),
            KeyCode::Home => dialog.choose(0),
            KeyCode::End => dialog.choose(last),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::FrontEnd as _;
    use crate::matrix::Update;
    use crate::{model::RoomEntry, theme};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn poll(room: &str, event_id: &str, question: &str, ts_ms: u64) -> OpenPoll {
        OpenPoll {
            room: room.into(),
            room_name: "Lunch".into(),
            event_id: event_id.into(),
            ts_ms,
            question: question.into(),
            ..OpenPoll::default()
        }
    }

    /// Two rooms, none open.
    fn app() -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        let room = |id: &str, name: &str| RoomEntry {
            id: id.into(),
            name: name.into(),
            ..RoomEntry::default()
        };
        app.tell(Update::Rooms(vec![
            room("!z", "Lunch"),
            room("!a", "Attic"),
        ]));
        app
    }

    fn typed(app: &mut App, text: &str) -> Vec<Command> {
        app.focus = Focus::Composer;
        app.composer.set(text);
        app.on_event(key(KeyCode::Enter))
    }

    #[test]
    fn the_command_asks_and_the_dialog_waits_for_the_answer() {
        let mut app = app();
        let commands = typed(&mut app, "/polls");
        assert!(
            matches!(&commands[..], [Command::OpenPolls { .. }]),
            "{commands:?}"
        );
        let dialog = app.overlays.get::<PollsDialog>().unwrap();
        assert!(dialog.waiting);
        assert!(dialog.polls.is_empty());
        // Nothing to open yet.
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<PollsDialog>());

        // None found: the dialog stays and says so (drawn in `ui.rs`).
        app.tell(Update::OpenPolls {
            nth: 0,
            polls: Vec::new(),
        });
        let dialog = app.overlays.get::<PollsDialog>().unwrap();
        assert!(!dialog.waiting);
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        app.on_event(key(KeyCode::Esc));
        assert!(app.overlays.is_empty());
        // An answer nobody waits for opens nothing.
        app.tell(Update::OpenPolls {
            nth: 0,
            polls: vec![poll("!z", "$p", "Lunch?", 5)],
        });
        assert!(app.overlays.is_empty());
    }

    #[test]
    fn enter_opens_the_room_of_the_poll_under_the_cursor_at_its_message() {
        let mut app = app();
        typed(&mut app, "/polls");
        app.tell(Update::OpenPolls {
            nth: 0,
            polls: vec![
                poll("!z", "$new", "Dinner?", 9),
                poll("!a", "$mid", "Paint?", 7),
                poll("!z", "$old", "Lunch?", 5),
            ],
        });
        // Down, and no further than the last; Up back, Home, End.
        for _ in 0..5 {
            app.on_event(key(KeyCode::Down));
        }
        assert_eq!(app.overlays.get::<PollsDialog>().unwrap().cursor(), 2);
        app.on_event(key(KeyCode::Up));
        assert_eq!(app.overlays.get::<PollsDialog>().unwrap().cursor(), 1);
        app.on_event(key(KeyCode::Home));
        assert_eq!(app.overlays.get::<PollsDialog>().unwrap().cursor(), 0);
        app.on_event(key(KeyCode::End));
        app.on_event(key(KeyCode::Up));

        // Another account's answer puts a poll in front: the cursor
        // stays on the poll it was on.
        app.on_update(ForFrontEnd::OpenPolls {
            polls: vec![
                poll("!a", "$newest", "Roof?", 11),
                poll("!z", "$new", "Dinner?", 9),
                poll("!a", "$mid", "Paint?", 7),
                poll("!z", "$old", "Lunch?", 5),
            ],
            waiting: false,
        });
        assert_eq!(app.overlays.get::<PollsDialog>().unwrap().cursor(), 2);

        // As a search hit: the room, and the jump to the message.
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == "!a" && event_id == "$mid"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());
        assert_eq!(app.state.open_room, Some(RoomKey::from("!a")));
        assert_eq!(app.state.jump(), Some("$mid"));
    }

    #[test]
    fn a_poll_of_a_room_that_went_opens_nothing_else() {
        let mut app = app();
        let mut commands = Vec::new();
        app.open(RoomKey::from("!a"), &mut commands);
        typed(&mut app, "/polls");
        app.tell(Update::OpenPolls {
            nth: 0,
            polls: vec![poll("!gone", "$p", "Lunch?", 5)],
        });
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.state.open_room, Some(RoomKey::from("!a")));
        assert_eq!(app.state.jump(), None);
    }
}
