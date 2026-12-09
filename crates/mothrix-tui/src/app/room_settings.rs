// SPDX-License-Identifier: MPL-2.0

//! A room's settings (`s` in the room info): who may join, who can read the
//! history, encryption, and the level each permission needs. A row's value
//! is chosen with ←/→ and set with Enter. The rows, what each may become
//! and what that means are the core's (`RoomSettings::rows`), and so is
//! the command a choice sends (`RoomSettings::change`); this keeps only the
//! cursor and the choice.

use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use crate::{
    matrix::Command,
    model::RoomDetails,
    room_settings::{RoomSettings, Row, step},
};

#[derive(Clone, Debug)]
pub struct RoomSettingsDialog {
    pub room_id: String,
    settings: RoomSettings,
    /// The core's rows of `settings`.
    rows: Vec<Row>,
    pub cursor: usize,
    /// Which of the choices of the row under the cursor is chosen, until
    /// it is set; never the value the row has.
    pub chosen: Option<usize>,
}

impl RoomSettingsDialog {
    pub fn new(room_id: String, settings: RoomSettings) -> Self {
        Self {
            room_id,
            rows: settings.rows(),
            settings,
            cursor: 0,
            chosen: None,
        }
    }

    /// The room's settings as they are now: what was chosen stays chosen
    /// where it is still a change it may make.
    fn set_settings(&mut self, settings: RoomSettings) {
        let chosen = self
            .chosen
            .and_then(|index| self.row().choices.get(index))
            .map(|choice| choice.value.clone());
        self.rows = settings.rows();
        self.settings = settings;
        self.chosen = chosen.and_then(|value| {
            self.row()
                .choices
                .iter()
                .position(|choice| choice.value == value && !choice.current)
        });
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// The row under the cursor.
    pub fn row(&self) -> &Row {
        &self.rows[self.cursor.min(self.rows.len() - 1)]
    }

    /// The value of row `index` in words, the chosen one where there is one.
    pub fn value(&self, index: usize) -> &str {
        let row = &self.rows[index];
        self.chosen
            .filter(|_| index == self.cursor)
            .and_then(|chosen| row.choices.get(chosen))
            .map_or(&row.value, |choice| &choice.label)
    }

    /// Choose the next value of the row under the cursor (the one before);
    /// back at the one it has, nothing is chosen.
    fn step(&mut self, forward: bool) {
        let choices = &self.row().choices;
        if choices.is_empty() {
            return;
        }
        let current = choices.iter().position(|choice| choice.current);
        let indices: Vec<usize> = (0..choices.len()).collect();
        let now = self.chosen.or(current).unwrap_or(0);
        let next = step(&indices, now, forward);
        self.chosen = (Some(next) != current).then_some(next);
    }

    /// The command that sets what was chosen.
    fn command(&self) -> Option<Command> {
        let row = self.row();
        let choice = row.choices.get(self.chosen?)?;
        self.settings.change(&self.room_id, &row.key, &choice.value)
    }

    /// What the line under the rows says about the row under the cursor:
    /// what can be done, and what the core says of the choice, else of
    /// the row (one of them, so that it fits a narrow panel).
    pub fn hint(&self) -> String {
        let row = self.row();
        let note = row.note.as_deref();
        let (first, said) = match self.chosen.and_then(|index| row.choices.get(index)) {
            Some(choice) => (
                "Enter sets it, Esc leaves it as it is.",
                choice.warning.as_deref().or(note),
            ),
            None if !row.choices.is_empty() => ("←/→ choose.", note),
            None => return note.unwrap_or("You may not change this here.").to_owned(),
        };
        match said {
            Some(said) => format!("{first} {said}"),
            None => first.to_owned(),
        }
    }
}

impl App {
    /// The room's settings, over the room info they were asked from: a
    /// dialog over the dialog, the panel's second page in the panel.
    pub(super) fn open_room_settings(&mut self, room_id: String, settings: RoomSettings) {
        let dialog = RoomSettingsDialog::new(room_id, settings);
        match &mut self.panel {
            Some(panel) if !self.overlays.is_open::<super::RoomInfo>() => {
                panel.settings = Some(dialog);
            }
            _ => self.overlays.open(dialog),
        }
    }

    /// The settings the keys and clicks are for: the dialog's where it is
    /// open, else the panel's.
    fn room_settings_mut(&mut self) -> Option<&mut RoomSettingsDialog> {
        if self.overlays.is_open::<RoomSettingsDialog>() {
            self.overlays.get_mut::<RoomSettingsDialog>()
        } else {
            self.panel.as_mut()?.settings.as_mut()
        }
    }

    /// Done with the settings: back to the room info.
    fn close_room_settings(&mut self) {
        if self.overlays.is_open::<RoomSettingsDialog>() {
            self.overlays.close::<RoomSettingsDialog>();
        } else if let Some(panel) = &mut self.panel {
            panel.settings = None;
        }
    }

    /// New details of a room: the settings dialog shows them.
    pub(super) fn room_settings_changed(&mut self, details: &RoomDetails) {
        let panel = self
            .panel
            .as_mut()
            .and_then(|panel| panel.settings.as_mut());
        for dialog in [self.overlays.get_mut::<RoomSettingsDialog>(), panel]
            .into_iter()
            .flatten()
        {
            if dialog.room_id == details.room_id {
                dialog.set_settings(details.settings.clone());
            }
        }
    }

    pub(super) fn on_room_settings_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let Some(dialog) = self.room_settings_mut() else {
            return;
        };
        let count = dialog.rows().len();
        match key.code {
            KeyCode::Esc if dialog.chosen.is_some() => dialog.chosen = None,
            KeyCode::Esc | KeyCode::Char('q') => self.close_room_settings(),
            KeyCode::Up | KeyCode::Char('k') => {
                dialog.chosen = None;
                dialog.cursor = (dialog.cursor + count - 1) % count;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                dialog.chosen = None;
                dialog.cursor = (dialog.cursor + 1) % count;
            }
            KeyCode::Right | KeyCode::Char('l' | ' ') | KeyCode::Tab => dialog.step(true),
            KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => dialog.step(false),
            KeyCode::Enter => self.room_setting_set(commands),
            _ => {}
        }
    }

    /// Set what was chosen in the row under the cursor; with nothing
    /// chosen, Enter chooses the next value.
    pub(super) fn room_setting_set(&mut self, commands: &mut Vec<Command>) {
        let Some(dialog) = self.room_settings_mut() else {
            return;
        };
        match dialog.command() {
            Some(command) => {
                commands.push(command);
                dialog.chosen = None;
            }
            None => dialog.step(true),
        }
    }

    /// A click on a row: the cursor there, and its next value chosen.
    pub(super) fn room_setting_clicked(&mut self, row: usize) {
        if let Some(dialog) = self.room_settings_mut() {
            if dialog.cursor != row {
                dialog.cursor = row;
                dialog.chosen = None;
            }
            dialog.step(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::accounts::Frontend as _;
    use crossterm::event::{Event, KeyModifiers};

    use super::*;
    use crate::{
        app::RoomInfo,
        matrix::Update,
        model::{RoomEntry, RoomMember},
        room_settings::{ADMIN, History, Joining, Level, MODERATOR, Permission},
        theme,
    };

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn settings(own: i64) -> RoomSettings {
        RoomSettings {
            own_level: own,
            levels: Permission::ALL
                .into_iter()
                .map(|permission| Level {
                    permission,
                    level: match permission {
                        Permission::UsersDefault | Permission::Send | Permission::Invite => 0,
                        Permission::Kick | Permission::Ban | Permission::Redact => MODERATOR,
                        _ => ADMIN,
                    },
                })
                .collect(),
            ..RoomSettings::default()
        }
    }

    fn member(id: &str, name: &str, level: i64, banned: bool) -> RoomMember {
        RoomMember {
            user_id: id.into(),
            name: name.into(),
            level,
            banned,
            ..RoomMember::default()
        }
    }

    fn open(own: i64) -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.tell(Update::Rooms(vec![RoomEntry {
            id: "!a".into(),
            name: "Lunch".into(),
            ..RoomEntry::default()
        }]));
        let mut commands = Vec::new();
        app.open_room_info("!a".into(), &mut commands);
        app.tell(Update::RoomDetails(RoomDetails {
            room_id: "!a".into(),
            members: vec![
                member("@me:x", "Me", own, false),
                member("@amy:x", "Amy", 0, false),
                member("@eve:x", "Eve", 0, true),
            ],
            can_ban: own >= MODERATOR,
            can_kick: own >= MODERATOR,
            settings: settings(own),
            ..RoomDetails::default()
        }));
        app
    }

    #[test]
    fn an_admin_makes_someone_a_moderator_and_lets_a_banned_one_back() {
        let mut app = open(ADMIN);
        app.on_event(key(KeyCode::Down));
        assert!(app.on_event(key(KeyCode::Char('r'))).is_empty());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::SetRole { user_id, level: 50, .. }] if user_id == "@amy:x"),
            "{commands:?}"
        );
        // Banned: no role, but back in.
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Char('x')));
        assert!(app.notice.as_deref().unwrap().contains("u lets them back"));
        let commands = app.on_event(key(KeyCode::Char('u')));
        assert!(
            matches!(&commands[..], [Command::Unban { user_id, .. }] if user_id == "@eve:x"),
            "{commands:?}"
        );
    }

    #[test]
    fn a_member_changes_no_roles() {
        let mut app = open(0);
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Char('r')));
        assert!(
            app.notice
                .as_deref()
                .unwrap()
                .contains("may not change the role")
        );
        let info = app.overlays.get::<RoomInfo>().unwrap();
        assert!(matches!(info.mode, crate::app::InfoMode::List));
    }

    #[test]
    fn settings_are_chosen_then_set() {
        let mut app = open(ADMIN);
        app.on_event(key(KeyCode::Char('s')));
        assert!(app.overlays.is_open::<RoomSettingsDialog>());
        // Who may join: invited → asks → anyone, set with Enter.
        app.on_event(key(KeyCode::Right));
        app.on_event(key(KeyCode::Right));
        let dialog = app.overlays.get::<RoomSettingsDialog>().unwrap();
        assert_eq!(dialog.value(0), "anyone");
        assert!(dialog.hint().contains("address"));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::SetJoining {
                    joining: Joining::Public,
                    ..
                }]
            ),
            "{commands:?}"
        );
        // Encryption asks before it is turned on.
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Down));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(
            app.overlays
                .get::<RoomSettingsDialog>()
                .unwrap()
                .hint()
                .contains("cannot be turned off")
        );
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::EnableEncryption { .. }]),
            "{commands:?}"
        );
        // Writing messages: moderators and up.
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Right));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(
                &commands[..],
                [Command::SetPermission {
                    permission: Permission::Send,
                    level: 50,
                    ..
                }]
            ),
            "{commands:?}"
        );
        // Esc drops a choice, then closes.
        app.on_event(key(KeyCode::Right));
        app.on_event(key(KeyCode::Esc));
        assert!(
            app.overlays
                .get::<RoomSettingsDialog>()
                .unwrap()
                .chosen
                .is_none()
        );
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<RoomSettingsDialog>());
    }

    #[test]
    fn a_moderator_sees_the_settings_and_changes_none() {
        let mut app = open(MODERATOR);
        app.on_event(key(KeyCode::Char('s')));
        app.on_event(key(KeyCode::Right));
        let dialog = app.overlays.get::<RoomSettingsDialog>().unwrap();
        assert_eq!(dialog.chosen, None);
        assert_eq!(dialog.hint(), "You may not change this here.");
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
    }

    #[test]
    fn the_hint_says_what_the_core_says_of_a_row_and_a_choice() {
        let mut app = open(ADMIN);
        app.on_event(key(KeyCode::Char('s')));
        let hint = |app: &App| app.overlays.get::<RoomSettingsDialog>().unwrap().hint();
        // The history: any change counts from now on; anyone says what
        // it means instead.
        app.on_event(key(KeyCode::Down));
        assert_eq!(
            hint(&app),
            "←/→ choose. A change counts for messages from now on."
        );
        app.on_event(key(KeyCode::Right));
        assert_eq!(
            hint(&app),
            "Enter sets it, Esc leaves it as it is. A change counts for messages from now on."
        );
        app.on_event(key(KeyCode::Esc));
        app.on_event(key(KeyCode::Left));
        assert_eq!(
            app.overlays.get::<RoomSettingsDialog>().unwrap().value(1),
            "anyone, without joining"
        );
        assert_eq!(
            hint(&app),
            "Enter sets it, Esc leaves it as it is. Its messages can then be read without joining."
        );
        // New details while it is chosen: still chosen, and back where the
        // room is now, nothing to set.
        let mut details = RoomDetails {
            room_id: "!a".into(),
            settings: settings(ADMIN),
            ..RoomDetails::default()
        };
        app.tell(Update::RoomDetails(details.clone()));
        assert_eq!(
            app.overlays.get::<RoomSettingsDialog>().unwrap().chosen,
            Some(3)
        );
        details.settings.history = History::Anyone;
        app.tell(Update::RoomDetails(details.clone()));
        assert_eq!(
            app.overlays.get::<RoomSettingsDialog>().unwrap().chosen,
            None
        );
        // Who may join, set by another app.
        details.settings.joining = Joining::Restricted;
        app.tell(Update::RoomDetails(details));
        app.on_event(key(KeyCode::Up));
        assert_eq!(
            hint(&app),
            "Set by another app; mothrix leaves it as it is."
        );
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
    }
}
