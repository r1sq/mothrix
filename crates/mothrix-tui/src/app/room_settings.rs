// SPDX-License-Identifier: MPL-2.0

//! A room's settings (`s` in the room info): who may join, who can read the
//! history, encryption, and the level each permission needs. A row's value
//! is chosen with ←/→ and set with Enter; what may be changed is the core's
//! to say (`room_settings::RoomSettings`).

use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use crate::{
    matrix::Command,
    model::RoomDetails,
    room_settings::{History, Joining, Permission, RoomSettings, step},
};

/// One row of the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsRow {
    Joining,
    History,
    Encryption,
    Permission(Permission),
}

/// A value being chosen for a row, not yet set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chosen {
    Joining(Joining),
    History(History),
    /// Turning encryption on, asked once more.
    Encrypt,
    Level(i64),
}

#[derive(Clone, Debug)]
pub struct RoomSettingsDialog {
    pub room_id: String,
    pub settings: RoomSettings,
    pub cursor: usize,
    /// The value chosen for the row under the cursor, until it is set.
    pub chosen: Option<Chosen>,
}

impl RoomSettingsDialog {
    pub fn rows() -> Vec<SettingsRow> {
        [
            SettingsRow::Joining,
            SettingsRow::History,
            SettingsRow::Encryption,
        ]
        .into_iter()
        .chain(Permission::ALL.into_iter().map(SettingsRow::Permission))
        .collect()
    }

    pub fn row(&self) -> SettingsRow {
        Self::rows()[self.cursor.min(Self::rows().len() - 1)]
    }

    /// Whether we may change the row.
    pub fn may_change(&self, row: SettingsRow) -> bool {
        let settings = &self.settings;
        match row {
            SettingsRow::Joining => {
                settings.may_change_joining() && Joining::CHOICES.contains(&settings.joining)
            }
            SettingsRow::History => settings.may_change_history(),
            SettingsRow::Encryption => settings.may_encrypt(),
            SettingsRow::Permission(permission) => {
                settings.permission_choices(permission).len() > 1
            }
        }
    }

    /// The row's value in words, the chosen one where there is one.
    pub fn value(&self, row: SettingsRow) -> String {
        let chosen = self.chosen.filter(|_| row == self.row());
        let settings = &self.settings;
        match (row, chosen) {
            (SettingsRow::Joining, Some(Chosen::Joining(joining))) => joining.label().to_owned(),
            (SettingsRow::Joining, _) => settings.joining.label().to_owned(),
            (SettingsRow::History, Some(Chosen::History(history))) => history.label().to_owned(),
            (SettingsRow::History, _) => settings.history.label().to_owned(),
            (SettingsRow::Encryption, Some(Chosen::Encrypt)) => "on".to_owned(),
            (SettingsRow::Encryption, _) if settings.encrypted => "on".to_owned(),
            (SettingsRow::Encryption, _) => "off".to_owned(),
            (SettingsRow::Permission(permission), Some(Chosen::Level(level))) => {
                settings.who(permission, level)
            }
            (SettingsRow::Permission(permission), _) => {
                settings.who(permission, settings.level(permission))
            }
        }
    }

    /// Choose the next value of the row under the cursor (the one before).
    fn step(&mut self, forward: bool) {
        let row = self.row();
        if !self.may_change(row) {
            return;
        }
        let settings = &self.settings;
        let now = self.chosen;
        self.chosen = match row {
            SettingsRow::Joining => {
                let now = match now {
                    Some(Chosen::Joining(joining)) => joining,
                    _ => settings.joining,
                };
                Some(Chosen::Joining(step(&Joining::CHOICES, now, forward)))
            }
            SettingsRow::History => {
                let now = match now {
                    Some(Chosen::History(history)) => history,
                    _ => settings.history,
                };
                Some(Chosen::History(step(&History::CHOICES, now, forward)))
            }
            SettingsRow::Encryption => match now {
                Some(Chosen::Encrypt) => None,
                _ => Some(Chosen::Encrypt),
            },
            SettingsRow::Permission(permission) => {
                let now = match now {
                    Some(Chosen::Level(level)) => level,
                    _ => settings.level(permission),
                };
                let choices = settings.permission_choices(permission);
                Some(Chosen::Level(step(&choices, now, forward)))
            }
        };
        // Back where it was: nothing to set.
        let unchanged = match (row, self.chosen) {
            (SettingsRow::Joining, Some(Chosen::Joining(joining))) => joining == settings.joining,
            (SettingsRow::History, Some(Chosen::History(history))) => history == settings.history,
            (SettingsRow::Permission(permission), Some(Chosen::Level(level))) => {
                level == settings.level(permission)
            }
            _ => false,
        };
        if unchanged {
            self.chosen = None;
        }
    }

    /// The command that sets what was chosen.
    fn command(&self) -> Option<Command> {
        let room_id = self.room_id.clone();
        Some(match (self.row(), self.chosen?) {
            (SettingsRow::Joining, Chosen::Joining(joining)) => {
                Command::SetJoining { room_id, joining }
            }
            (SettingsRow::History, Chosen::History(history)) => {
                Command::SetHistory { room_id, history }
            }
            (SettingsRow::Encryption, Chosen::Encrypt) => Command::EnableEncryption { room_id },
            (SettingsRow::Permission(permission), Chosen::Level(level)) => Command::SetPermission {
                room_id,
                permission,
                level,
            },
            _ => return None,
        })
    }

    /// What the line under the rows says about the row under the cursor.
    pub fn hint(&self) -> String {
        let row = self.row();
        if self.chosen == Some(Chosen::Encrypt) {
            return "Enter turns encryption on; it cannot be turned off again, and \
                    bridges and bots may no longer read the room."
                .to_owned();
        }
        if self.chosen.is_some() {
            let more = match (row, self.chosen) {
                (SettingsRow::Joining, Some(Chosen::Joining(Joining::Public))) => {
                    " Anyone who knows the room's address can then come in."
                }
                (SettingsRow::History, Some(Chosen::History(History::Anyone))) => {
                    " Its messages can then be read without joining."
                }
                (SettingsRow::History, _) => " It counts for messages from now on.",
                _ => "",
            };
            return format!("Enter sets it, Esc leaves it as it is.{more}");
        }
        if self.may_change(row) {
            return "←/→ choose.".to_owned();
        }
        match row {
            SettingsRow::Encryption if self.settings.encrypted => {
                "Encryption cannot be turned off.".to_owned()
            }
            SettingsRow::Joining if self.settings.may_change_joining() => {
                "Set by another app; mothrix leaves it as it is.".to_owned()
            }
            _ => "You may not change this here.".to_owned(),
        }
    }
}

impl App {
    /// The room's settings, over the room info they were asked from: a
    /// dialog over the dialog, the panel's second page in the panel.
    pub(super) fn open_room_settings(&mut self, room_id: String, settings: RoomSettings) {
        let dialog = RoomSettingsDialog {
            room_id,
            settings,
            cursor: 0,
            chosen: None,
        };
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
                dialog.settings = details.settings.clone();
            }
        }
    }

    pub(super) fn on_room_settings_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let Some(dialog) = self.room_settings_mut() else {
            return;
        };
        let count = RoomSettingsDialog::rows().len();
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
    use crossterm::event::{Event, KeyModifiers};

    use super::*;
    use crate::{
        app::RoomInfo,
        matrix::Update,
        model::{RoomEntry, RoomMember},
        room_settings::{ADMIN, Level, MODERATOR},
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
        app.on_update(Update::Rooms(vec![RoomEntry {
            id: "!a".into(),
            name: "Lunch".into(),
            ..RoomEntry::default()
        }]));
        let mut commands = Vec::new();
        app.open_room_info("!a".into(), &mut commands);
        app.on_update(Update::RoomDetails(RoomDetails {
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
        assert_eq!(dialog.value(SettingsRow::Joining), "anyone");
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
}
