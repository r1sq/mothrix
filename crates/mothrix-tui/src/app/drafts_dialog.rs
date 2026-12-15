// SPDX-License-Identifier: MPL-2.0

//! The drafts dialog (`/drafts`): where something was written and not
//! sent, as core lists it ([`ClientState::draft_rows`]): the room, its
//! account where there are several, and whether it is a thread's. What
//! was written shows only after `t`, for as long as the dialog is open.
//! Enter (or a click) opens the conversation, with its draft in the
//! message box, the way a room or a thread is opened anywhere
//! ([`App::open`], [`App::enter_thread`]).

use super::*;
use crate::drafts::DraftRow;

/// The drafts dialog: the draft the cursor is on, and whether the texts
/// show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DraftsDialog {
    /// The conversation whose draft the cursor is on, not its row: Enter
    /// opens what the cursor was put on, also when a room went from the
    /// list meanwhile.
    pub on: Option<Conversation>,
    /// What was written shows beside where (`t`).
    pub texts: bool,
}

/// The conversation a row's draft is of.
fn conversation(row: &DraftRow) -> Conversation {
    Conversation::new(row.room.clone(), row.thread.clone())
}

impl App {
    /// Show the unfinished drafts (`/drafts`).
    pub(super) fn open_drafts(&mut self) {
        // What the message box holds is the draft of the conversation
        // shown, and `state.drafts` has it only once that is left: told
        // now, so that the list is right for it too. (The command was
        // just taken from the box, so there is none: a draft found when
        // the conversation was opened and deleted since is not listed.)
        if let Some(shown) = self.state.conversation() {
            self.keep_draft(&shown);
        }
        let rows = self.state.draft_rows();
        let Some(first) = rows.first() else {
            self.notice = Some("No unfinished drafts.".to_owned());
            return;
        };
        self.overlays.open(DraftsDialog {
            on: Some(conversation(first)),
            texts: false,
        });
    }

    /// The row of the drafts dialog the cursor is on: where its draft is
    /// among those listed now, if it still is.
    pub fn drafts_cursor(&self) -> Option<usize> {
        let on = self.overlays.get::<DraftsDialog>()?.on.as_ref()?;
        self.state
            .draft_rows()
            .iter()
            .position(|row| conversation(row) == *on)
    }

    /// Put the drafts dialog's cursor on this row of what it lists now.
    fn drafts_choose(&mut self, row: usize) {
        let on = self.state.draft_rows().get(row).map(conversation);
        if let Some(dialog) = self.overlays.get_mut::<DraftsDialog>() {
            dialog.on = on;
        }
    }

    /// Show what was written in each draft, or only where again.
    pub(super) fn drafts_show_texts(&mut self) {
        if let Some(dialog) = self.overlays.get_mut::<DraftsDialog>() {
            dialog.texts = !dialog.texts;
        }
    }

    /// Open the conversation a draft was written in; the message box
    /// takes the draft up, and keeps what it held for the conversation
    /// left (`changed_conversation`, as with every room or thread opened).
    pub(super) fn open_draft(&mut self, of: Conversation, commands: &mut Vec<Command>) {
        if self.overlays.take::<DraftsDialog>().is_none() {
            return;
        }
        let Conversation { room, thread } = of;
        // The room, unless it is open and a thread of it is asked for:
        // opening the open room leads out of its thread, which is the
        // way to the room's own draft.
        if self.state.open_room.as_ref() != Some(&room) || thread.is_none() {
            self.open(room.clone(), commands);
        }
        // The thread, where the room did open (an invitation only asks).
        if let Some(thread) = thread
            && self.state.open_room.as_ref() == Some(&room)
        {
            self.enter_thread(thread, commands);
        }
    }

    pub(super) fn on_drafts_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let cursor = self.drafts_cursor();
        let Some(dialog) = self.overlays.get::<DraftsDialog>() else {
            return;
        };
        let last = self.state.draft_rows().len().saturating_sub(1);
        match crate::keys::as_arrow(key).code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<DraftsDialog>(),
            KeyCode::Char('t') => self.drafts_show_texts(),
            // The draft the cursor was put on, if it is still listed: if
            // it went, no other in its row is opened.
            KeyCode::Enter => {
                if let Some(of) = dialog.on.clone().filter(|_| cursor.is_some()) {
                    self.open_draft(of, commands);
                }
            }
            KeyCode::Up => self.drafts_choose(cursor.map_or(0, |row| row.saturating_sub(1))),
            KeyCode::Down => self.drafts_choose(cursor.map_or(0, |row| (row + 1).min(last))),
            KeyCode::Home => self.drafts_choose(0),
            KeyCode::End => self.drafts_choose(last),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::FrontEnd as _;
    use crate::matrix::Update;
    use crate::{matrix::SyncStatus, model::RoomEntry, theme};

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

    /// Two accounts with a room "Lunch" each, and "Attic"; no room open.
    fn app() -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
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

    /// Open the draft `down` rows below the first.
    fn pick(app: &mut App, down: usize) -> Vec<Command> {
        typed(app, "/drafts");
        assert!(app.overlays.is_open::<DraftsDialog>());
        for _ in 0..down {
            app.on_event(key(KeyCode::Down));
        }
        app.on_event(key(KeyCode::Enter))
    }

    #[test]
    fn each_draft_opens_its_own_conversation_with_its_own_text() {
        let mut app = app();
        let lunch = RoomKey::from("!z");
        let other = RoomKey::from("work/!z");
        // Two threads of one room, the room itself, and the room of the
        // same name on the other account: written the way one writes.
        let mut commands = Vec::new();
        app.open(lunch.clone(), &mut commands);
        app.composer.set("to the room");
        app.enter_thread("$one".into(), &mut commands);
        app.composer.set("to the first thread");
        app.enter_thread("$two".into(), &mut commands);
        app.composer.set("to the second thread");
        app.open(other.clone(), &mut commands);
        app.composer.set("to the other Lunch");
        app.open(RoomKey::from("!a"), &mut commands);
        assert!(app.composer.is_empty());

        // In core's order: the room, its threads, the other account's.
        let listed: Vec<String> = app
            .state
            .draft_rows()
            .into_iter()
            .map(|row| row.text)
            .collect();
        assert_eq!(
            listed,
            [
                "to the room",
                "to the first thread",
                "to the second thread",
                "to the other Lunch"
            ]
        );

        // The second thread: its room opens, then the thread in it.
        let commands = pick(&mut app, 2);
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::OpenThread { event_id }]
                    if *room == lunch && event_id == "$two"
            ),
            "{commands:?}"
        );
        assert!(!app.overlays.is_open::<DraftsDialog>());
        assert_eq!(app.state.open_thread.as_deref(), Some("$two"));
        assert_eq!(app.composer.text(), "to the second thread");

        // From there the first thread: the room is open already. What
        // the box held stays the second thread's, changed as it was.
        app.composer.set("to the second thread, and more");
        // The command is typed into an empty box: by way of the room,
        // whose own draft is deleted there.
        let mut commands = Vec::new();
        app.leave_thread(&mut commands);
        assert_eq!(app.composer.text(), "to the room");
        app.composer.clear();
        let commands = pick(&mut app, 0);
        assert!(
            matches!(&commands[..], [Command::OpenThread { event_id }] if event_id == "$one"),
            "{commands:?}"
        );
        assert_eq!(app.composer.text(), "to the first thread");

        // The room's own draft was deleted in its box, so it is not
        // listed any more; the other thread's is as it was left.
        let mut commands = Vec::new();
        app.open(RoomKey::from("!a"), &mut commands);
        let listed: Vec<String> = app
            .state
            .draft_rows()
            .into_iter()
            .map(|row| row.text)
            .collect();
        assert_eq!(
            listed,
            [
                "to the first thread",
                "to the second thread, and more",
                "to the other Lunch"
            ]
        );

        // The other account's Lunch: only its own text.
        let commands = pick(&mut app, 2);
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == other),
            "{commands:?}"
        );
        assert_eq!(app.state.open_room.as_ref(), Some(&other));
        assert_eq!(app.state.open_thread, None);
        assert_eq!(app.composer.text(), "to the other Lunch");
        // Nothing was lost on the way.
        let (_, drafts) = app.session_state();
        assert_eq!(
            drafts.get(&lunch, Some("$one")),
            Some("to the first thread")
        );
        assert_eq!(
            drafts.get(&lunch, Some("$two")),
            Some("to the second thread, and more")
        );
        assert_eq!(drafts.get(&other, None), Some("to the other Lunch"));
        assert_eq!(drafts.len(), 3);
    }

    #[test]
    fn a_room_s_own_draft_is_opened_out_of_its_thread() {
        let mut app = app();
        let lunch = RoomKey::from("!z");
        let mut commands = Vec::new();
        app.open(lunch.clone(), &mut commands);
        app.composer.set("to the room");
        app.enter_thread("$one".into(), &mut commands);
        // The room's draft from inside its thread: back to the room.
        let commands = pick(&mut app, 0);
        assert!(
            matches!(&commands[..], [Command::CloseThread]),
            "{commands:?}"
        );
        assert_eq!(app.state.open_thread, None);
        assert_eq!(app.composer.text(), "to the room");
    }

    #[test]
    fn a_recovery_key_and_what_was_deleted_are_not_listed_and_no_draft_says_so() {
        let mut app = app();
        let mut commands = Vec::new();
        app.open(RoomKey::from("!z"), &mut commands);
        app.composer.set("/recover EsTc 1234");
        app.open(RoomKey::from("!a"), &mut commands);
        typed(&mut app, "/drafts");
        assert!(!app.overlays.is_open::<DraftsDialog>());
        assert_eq!(app.notice.as_deref(), Some("No unfinished drafts."));

        // A draft found in the box and deleted there is none, though the
        // conversation was not left since.
        app.restore_session(None, {
            let mut drafts = crate::drafts::Drafts::default();
            drafts.keep(&RoomKey::from("!z"), None, "left here");
            drafts
        });
        app.open(RoomKey::from("!z"), &mut commands);
        assert_eq!(app.composer.text(), "left here");
        app.composer.clear();
        typed(&mut app, "/drafts");
        assert!(!app.overlays.is_open::<DraftsDialog>());
    }

    #[test]
    fn the_texts_show_only_when_asked_and_the_cursor_stays_on_its_draft() {
        let mut app = app();
        app.state.drafts.keep(&RoomKey::from("!a"), None, "attic");
        app.state.drafts.keep(&RoomKey::from("!z"), None, "lunch");
        typed(&mut app, "/drafts");
        let dialog = app.overlays.get::<DraftsDialog>().unwrap();
        assert!(!dialog.texts);
        assert_eq!(app.drafts_cursor(), Some(0));
        app.on_event(key(KeyCode::Char('t')));
        assert!(app.overlays.get::<DraftsDialog>().unwrap().texts);
        // Down, and no further than the last; Up back.
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.drafts_cursor(), Some(1));
        // The draft above goes (its room was left on another device):
        // the cursor is on the same draft, now the first.
        app.tell(Update::Rooms(vec![room("!z", "Lunch", 0)]));
        assert_eq!(app.drafts_cursor(), Some(0));
        // The one under the cursor goes: Enter opens no other.
        app.state.drafts.keep(&RoomKey::from("!z"), Some("$t"), "x");
        app.state.drafts.clear(&RoomKey::from("!z"), None);
        assert_eq!(app.drafts_cursor(), None);
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<DraftsDialog>());
        app.on_event(key(KeyCode::Esc));
        assert!(app.overlays.is_empty());
    }
}
