// SPDX-License-Identifier: MPL-2.0

//! The room info dialog: what the room is, who is in it, and what can be
//! done there (invite, remove, ban and let back, roles, rename, leave; the
//! room's settings are a dialog of their own, `room_settings.rs`).

use crossterm::event::{KeyCode, KeyEvent};

use super::{App, RoomMenu};
use crate::room_key::RoomKey;
use crate::{
    input::Input,
    matrix::Command,
    member::{self, Act, Refusal},
    model::{RoomDetails, RoomMember},
    room_settings::step,
};

/// What is being typed in the dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoInput {
    Invite,
    Name,
    Topic,
}

/// What the dialog asks about before doing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoConfirm {
    Kick,
    Ban,
    Leave,
}

#[derive(Clone, Debug)]
pub enum InfoMode {
    List,
    Input(InfoInput, Input),
    Confirm(InfoConfirm),
    /// Choosing the selected member's role: the level chosen.
    Role(i64),
}

#[derive(Clone, Debug)]
pub struct RoomInfo {
    pub room: RoomKey,
    /// `None` until the backend answered.
    pub details: Option<RoomDetails>,
    /// The member the cursor is on.
    pub cursor: usize,
    pub mode: InfoMode,
}

/// What the dialog's buttons and rows do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InfoAction {
    Select(usize),
    Invite,
    Kick,
    Ban,
    Message,
    /// Compare emoji with the selected person.
    Verify,
    Rename,
    Topic,
    Leave,
    /// Choose the selected member's role.
    Role,
    /// The next role (the one before, `false`) while choosing.
    RoleStep(bool),
    /// Let the selected banned member back.
    Unban,
    /// The room's settings dialog.
    Settings,
    Confirm,
    Back,
}

impl RoomInfo {
    pub fn selected(&self) -> Option<&RoomMember> {
        self.details.as_ref()?.members.get(self.cursor)
    }

    /// New details, if they are of this room.
    fn take(&mut self, details: &RoomDetails) {
        if self.room != details.room {
            return;
        }
        // The cursor stays on the person it was on: the list comes
        // anew after every invite and removal, and a "remove?" still
        // open must not then mean whoever moved up to that row.
        let on = self.selected().map(|member| member.user_id.clone());
        let at = on.and_then(|on| details.members.iter().position(|m| m.user_id == on));
        if at.is_none()
            && matches!(
                self.mode,
                InfoMode::Confirm(InfoConfirm::Kick | InfoConfirm::Ban) | InfoMode::Role(_)
            )
        {
            self.mode = InfoMode::List;
        }
        self.cursor = at
            .unwrap_or(self.cursor)
            .min(details.members.len().saturating_sub(1));
        self.details = Some(details.clone());
    }
}

/// Why something may not be done to a member, in the dialog's words
/// (with its keys).
fn refused(act: Act, refusal: Refusal, name: &str) -> String {
    let doing = match act {
        Act::Message => "start a chat with",
        Act::Verify => "verify",
        Act::Role => "change the role of",
        Act::Remove => "remove",
        Act::Ban => "ban",
        Act::LetBack => "let back",
    };
    match refusal {
        Refusal::Yourself => "Choose someone else in the list first.".to_owned(),
        Refusal::Banned => format!("{name} is banned: u lets them back."),
        Refusal::NotBanned => {
            "Only someone banned (at the end of the list) can be let back.".to_owned()
        }
        Refusal::NotAllowed => match act {
            Act::Remove => "You may not remove people in this room.".to_owned(),
            Act::Ban => "You may not ban people in this room.".to_owned(),
            Act::LetBack => "You may not lift bans in this room.".to_owned(),
            _ => format!("You may not {doing} {name}."),
        },
        Refusal::Above => format!("You may not {doing} {name}: their role is as high as yours."),
        Refusal::NotOnServer => crate::features::NOT_ON_ISERV.to_owned(),
    }
}

impl App {
    /// The room info the keys and clicks are for: the dialog's where it
    /// is open, else the panel's.
    pub(super) fn room_info(&self) -> Option<&RoomInfo> {
        if self.overlays.is_open::<RoomInfo>() {
            self.overlays.get::<RoomInfo>()
        } else {
            self.panel.as_ref().map(|panel| &panel.info)
        }
    }

    pub(super) fn room_info_mut(&mut self) -> Option<&mut RoomInfo> {
        if self.overlays.is_open::<RoomInfo>() {
            self.overlays.get_mut::<RoomInfo>()
        } else {
            self.panel.as_mut().map(|panel| &mut panel.info)
        }
    }

    /// Done with the room info: the dialog closes; the panel stays and
    /// gives the keys back.
    fn close_room_info(&mut self) {
        if self.overlays.is_open::<RoomInfo>() {
            self.overlays.close::<RoomInfo>();
        } else if self.focus == super::Focus::Panel {
            self.focus = super::Focus::Composer;
        }
    }

    /// Open the dialog for a room and ask the backend about it.
    pub(crate) fn open_room_info(&mut self, room: RoomKey, commands: &mut Vec<Command>) {
        self.overlays.close::<RoomMenu>();
        self.overlays.open(RoomInfo {
            room: room.clone(),
            details: None,
            cursor: 0,
            mode: InfoMode::List,
        });
        commands.push(Command::RoomDetails { room });
    }

    pub(super) fn on_room_details(&mut self, details: RoomDetails) {
        if let Some(info) = self.overlays.get_mut::<RoomInfo>() {
            info.take(&details);
        }
        if let Some(panel) = &mut self.panel {
            panel.info.take(&details);
        }
        self.room_settings_changed(&details);
    }

    /// Who we are in a room: its account's user.
    pub(crate) fn own_user_in(&self, key: &RoomKey) -> String {
        let owner = self
            .state
            .rooms
            .iter()
            .find(|room| room.id == *key)
            .map_or_else(|| self.active_account(), |room| room.account);
        self.state.accounts[owner].user_id.clone()
    }

    pub(super) fn room_info_action(&mut self, action: InfoAction, commands: &mut Vec<Command>) {
        // The room's account, which need not be the open room's: its
        // user is "me" here, and it starts the chat or the verification.
        let owner = self.room_info().and_then(|info| {
            self.state
                .rooms
                .iter()
                .find(|room| room.id == info.room)
                .map(|room| room.account)
        });
        let owner = owner.unwrap_or_else(|| self.active_account());
        let own = self.state.accounts[owner].user_id.clone();
        let features = self.state.features(owner);
        let to = |command| Command::To {
            account: owner,
            command: Box::new(command),
        };
        let Some(info) = self.room_info_mut() else {
            return;
        };
        let Some(details) = info.details.clone() else {
            if action == InfoAction::Back {
                self.close_room_info();
            }
            return;
        };
        let selected = info.selected().cloned();
        // What is done to the person under the cursor, where core's rule
        // lets it (`member::refused`); else why not, in this dialog's words.
        let act = match action {
            InfoAction::Message => Some(Act::Message),
            InfoAction::Verify => Some(Act::Verify),
            InfoAction::Role => Some(Act::Role),
            InfoAction::Kick => Some(Act::Remove),
            InfoAction::Ban => Some(Act::Ban),
            InfoAction::Unban => Some(Act::LetBack),
            _ => None,
        };
        if let Some(act) = act {
            let refusal = match &selected {
                Some(member) => member::refused(&details, member, &own, act, features)
                    .map(|refusal| refused(act, refusal, &member.name)),
                None if act == Act::Role => return,
                None if act == Act::LetBack => Some(refused(act, Refusal::NotBanned, "")),
                None => Some(refused(act, Refusal::Yourself, "")),
            };
            if let Some(refusal) = refusal {
                self.notice = Some(refusal);
                return;
            }
        }
        // From here on, what a member is asked about or done to is theirs
        // (`act` above said it may be).
        let other = selected.as_ref().filter(|member| member.user_id != own);
        let not_allowed = |what: &str| Some(format!("You may not {what} in this room."));
        match action {
            InfoAction::Select(index) if index < details.members.len() => {
                info.cursor = index;
                info.mode = InfoMode::List;
            }
            InfoAction::Select(_) => {}
            InfoAction::Invite if !details.can_invite => self.notice = not_allowed("invite"),
            InfoAction::Invite => info.mode = InfoMode::Input(InfoInput::Invite, Input::default()),
            InfoAction::Rename if !details.can_rename => self.notice = not_allowed("rename"),
            InfoAction::Rename => {
                let mut input = Input::default();
                input.set(&details.name);
                info.mode = InfoMode::Input(InfoInput::Name, input);
            }
            InfoAction::Topic if !details.can_set_topic => {
                self.notice = not_allowed("change the topic");
            }
            InfoAction::Topic => {
                let mut input = Input::default();
                input.set(details.topic.lines().next().unwrap_or_default());
                info.mode = InfoMode::Input(InfoInput::Topic, input);
            }
            InfoAction::Unban => {
                if let Some(member) = &selected {
                    commands.push(Command::Unban {
                        room: info.room.clone(),
                        user_id: member.user_id.clone(),
                    });
                }
            }
            InfoAction::Role => {
                if let Some(member) = &selected {
                    let mine = member.user_id == own;
                    let choices = details.settings.role_choices(member.level, mine);
                    info.mode = InfoMode::Role(step(&choices, member.level, true));
                }
            }
            InfoAction::RoleStep(forward) => {
                if let (InfoMode::Role(level), Some(member)) = (&mut info.mode, &selected) {
                    let choices = details
                        .settings
                        .role_choices(member.level, member.user_id == own);
                    *level = step(&choices, *level, forward);
                }
            }
            InfoAction::Settings => {
                let key = info.room.clone();
                self.open_room_settings(key, details.settings.clone());
            }
            InfoAction::Kick | InfoAction::Ban => {
                let (act, confirm) = if action == InfoAction::Kick {
                    (Act::Remove, InfoConfirm::Kick)
                } else {
                    (Act::Ban, InfoConfirm::Ban)
                };
                let name = other.map(|member| member.name.as_str()).unwrap_or_default();
                if member::question(act, name).is_some() {
                    info.mode = InfoMode::Confirm(confirm);
                } else if let Some(member) = other {
                    let (key, user_id) = (info.room.clone(), member.user_id.clone());
                    commands.push(match act {
                        Act::Remove => Command::Kick { room: key, user_id },
                        _ => Command::Ban { room: key, user_id },
                    });
                }
            }
            InfoAction::Leave => info.mode = InfoMode::Confirm(InfoConfirm::Leave),
            InfoAction::Verify => {
                if let Some(member) = other {
                    commands.push(to(Command::VerifyUser {
                        user_id: member.user_id.clone(),
                    }));
                    self.close_room_info();
                }
            }
            InfoAction::Message => {
                if let Some(member) = other {
                    commands.push(to(Command::StartDm {
                        user_id: member.user_id.clone(),
                    }));
                    self.close_room_info();
                }
            }
            InfoAction::Confirm => {
                let key = info.room.clone();
                match &info.mode {
                    InfoMode::List => {}
                    InfoMode::Role(level) => {
                        if let Some(member) = selected.filter(|member| member.level != *level) {
                            commands.push(Command::SetRole {
                                room: key,
                                user_id: member.user_id,
                                level: *level,
                            });
                        }
                        info.mode = InfoMode::List;
                    }
                    InfoMode::Input(what, input) => {
                        let typed = input.text().trim().to_owned();
                        let command = match what {
                            _ if typed.is_empty() && *what != InfoInput::Topic => None,
                            InfoInput::Invite => Some(Command::Invite {
                                room: key,
                                user_id: typed,
                            }),
                            InfoInput::Name => Some(Command::SetRoomName {
                                room: key,
                                name: typed,
                            }),
                            InfoInput::Topic => topic_changed(&details.topic, typed)
                                .map(|topic| Command::SetTopic { room: key, topic }),
                        };
                        commands.extend(command);
                        info.mode = InfoMode::List;
                    }
                    InfoMode::Confirm(what) => {
                        let user_id = other.map(|member| member.user_id.clone());
                        match (what, user_id) {
                            (InfoConfirm::Leave, _) => {
                                self.close_room_info();
                                commands.extend(self.forget_room(&key));
                                return;
                            }
                            (InfoConfirm::Kick, Some(user_id)) => {
                                commands.push(Command::Kick { room: key, user_id });
                            }
                            (InfoConfirm::Ban, Some(user_id)) => {
                                commands.push(Command::Ban { room: key, user_id });
                            }
                            _ => {}
                        }
                        info.mode = InfoMode::List;
                    }
                }
            }
            InfoAction::Back => match info.mode {
                InfoMode::List => self.close_room_info(),
                _ => info.mode = InfoMode::List,
            },
        }
    }

    /// Leave a room ([`crate::client_state::ClientState::leave`]: closed
    /// if open, its drafts gone): nothing of it stays on screen, nor in
    /// the message box. Returns what the account is to do.
    pub(crate) fn forget_room(&mut self, key: &RoomKey) -> Vec<Command> {
        let left = self.state.leave(key);
        if left.closed {
            self.clear_selection();
            self.focus = super::Focus::Sidebar;
            // The room's draft was in the box: it is not kept, nor waits
            // there for the next room.
            self.end_compose(false);
            self.composer.clear();
            self.composer_mentions.clear();
            self.state_dirty = true;
        }
        if self.cursor.room() == Some(key) {
            self.cursor = super::Cursor::Nowhere;
        }
        self.draft_extras
            .retain(|conversation, _| conversation.room != *key);
        left.commands()
    }

    pub(super) fn on_room_info_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let Some(info) = self.room_info_mut() else {
            return;
        };
        let count = info
            .details
            .as_ref()
            .map_or(0, |details| details.members.len());
        match &mut info.mode {
            InfoMode::List => {
                let action = match crate::keys::as_arrow(key).code {
                    KeyCode::Esc | KeyCode::Char('q') => InfoAction::Back,
                    KeyCode::Up if count > 0 => {
                        info.cursor = info.cursor.checked_sub(1).unwrap_or(count - 1);
                        return;
                    }
                    KeyCode::Down if count > 0 => {
                        info.cursor = (info.cursor + 1) % count;
                        return;
                    }
                    KeyCode::PageDown if count > 0 => {
                        info.cursor = (info.cursor + 10).min(count - 1);
                        return;
                    }
                    KeyCode::PageUp => {
                        info.cursor = info.cursor.saturating_sub(10);
                        return;
                    }
                    KeyCode::Char('i') => InfoAction::Invite,
                    KeyCode::Char('x') => InfoAction::Kick,
                    KeyCode::Char('b') => InfoAction::Ban,
                    KeyCode::Char('m') | KeyCode::Enter => InfoAction::Message,
                    KeyCode::Char('v') => InfoAction::Verify,
                    KeyCode::Char('n') => InfoAction::Rename,
                    KeyCode::Char('t') => InfoAction::Topic,
                    KeyCode::Char('L') => InfoAction::Leave,
                    KeyCode::Char('r') => InfoAction::Role,
                    KeyCode::Char('u') => InfoAction::Unban,
                    KeyCode::Char('s') => InfoAction::Settings,
                    _ => return,
                };
                self.room_info_action(action, commands);
            }
            InfoMode::Role(_) => {
                let action = match key.code {
                    KeyCode::Right | KeyCode::Char('l' | 'r') | KeyCode::Tab => {
                        InfoAction::RoleStep(true)
                    }
                    KeyCode::Left | KeyCode::Char('h') | KeyCode::BackTab => {
                        InfoAction::RoleStep(false)
                    }
                    KeyCode::Enter | KeyCode::Char('y') => InfoAction::Confirm,
                    _ => InfoAction::Back,
                };
                self.room_info_action(action, commands);
            }
            InfoMode::Input(_, input) => match key.code {
                KeyCode::Esc => self.room_info_action(InfoAction::Back, commands),
                KeyCode::Enter => self.room_info_action(InfoAction::Confirm, commands),
                _ => {
                    input.edit(key);
                }
            },
            InfoMode::Confirm(_) => match key.code {
                KeyCode::Char('y') | KeyCode::Enter => {
                    self.room_info_action(InfoAction::Confirm, commands);
                }
                _ => self.room_info_action(InfoAction::Back, commands),
            },
        }
    }
}

/// The room's topic once its first line, all the dialog's field holds,
/// was made `typed`: the other lines stay. Emptied, there is no topic at
/// all. None where nothing changed: nobody is to be told of that.
fn topic_changed(topic: &str, typed: String) -> Option<String> {
    let (first, rest) = topic
        .split_once('\n')
        .map_or((topic, None), |(first, rest)| (first, Some(rest)));
    if typed == first.trim() {
        return None;
    }
    Some(match rest {
        Some(rest) if !typed.is_empty() => format!("{typed}\n{rest}"),
        _ => typed,
    })
}

#[cfg(test)]
mod tests {
    use crate::accounts::FrontEnd as _;
    use crossterm::event::{Event, KeyModifiers};

    use super::*;
    use crate::{matrix::Update, model::RoomEntry, theme};

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
    }

    fn member(id: &str, name: &str, role: &str) -> RoomMember {
        RoomMember {
            user_id: id.into(),
            name: name.into(),
            invited: false,
            banned: false,
            level: match role {
                "admin" => 100,
                "moderator" => 50,
                _ => 0,
            },
        }
    }

    fn details(moderator: bool) -> RoomDetails {
        RoomDetails {
            room: "!a".into(),
            name: "Lunch Club".into(),
            members: vec![
                member("@me:x", "Me", if moderator { "admin" } else { "" }),
                member("@amy:x", "Amy", ""),
            ],
            can_invite: true,
            can_kick: moderator,
            can_ban: moderator,
            can_rename: moderator,
            can_set_topic: moderator,
            settings: crate::room_settings::RoomSettings {
                own_level: if moderator { 100 } else { 0 },
                ..Default::default()
            },
            ..RoomDetails::default()
        }
    }

    fn open(moderator: bool) -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.tell(Update::Rooms(vec![RoomEntry {
            id: "!a".into(),
            name: "Lunch Club".into(),
            ..RoomEntry::default()
        }]));
        let mut commands = Vec::new();
        app.open_room_info("!a".into(), &mut commands);
        assert!(matches!(&commands[..], [Command::RoomDetails { room }] if room == "!a"));
        app.tell(Update::RoomDetails(details(moderator)));
        app
    }

    #[test]
    fn removing_means_the_person_asked_about_even_when_the_list_changes() {
        let mut app = open(true);
        let with = |members: Vec<RoomMember>| {
            Update::RoomDetails(RoomDetails {
                members,
                ..details(true)
            })
        };
        let me = || member("@me:x", "Me", "admin");
        app.tell(with(vec![
            me(),
            member("@amy:x", "Amy", ""),
            member("@ben:x", "Ben", ""),
            member("@cleo:x", "Cleo", ""),
        ]));
        let mut commands = Vec::new();
        app.room_info_action(InfoAction::Select(2), &mut commands);
        app.room_info_action(InfoAction::Kick, &mut commands);
        // Amy went meanwhile: Ben is one row up, and still the one meant.
        app.tell(with(vec![
            me(),
            member("@ben:x", "Ben", ""),
            member("@cleo:x", "Cleo", ""),
        ]));
        app.room_info_action(InfoAction::Confirm, &mut commands);
        assert!(
            matches!(&commands[..], [Command::Kick { user_id, .. }] if user_id == "@ben:x"),
            "{commands:?}"
        );
        // The person asked about went: nobody else is removed instead.
        let mut commands = Vec::new();
        app.room_info_action(InfoAction::Select(2), &mut commands);
        app.room_info_action(InfoAction::Ban, &mut commands);
        app.tell(with(vec![me(), member("@ben:x", "Ben", "")]));
        app.room_info_action(InfoAction::Confirm, &mut commands);
        assert!(commands.is_empty(), "{commands:?}");
    }

    #[test]
    fn inviting_takes_a_typed_id() {
        let mut app = open(false);
        app.on_event(key(KeyCode::Char('i')));
        type_text(&mut app, "@ben:x");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Invite { room, user_id }]
                if room == "!a" && user_id == "@ben:x"),
            "{commands:?}"
        );
    }

    #[test]
    fn removing_someone_needs_the_right_and_a_confirmation() {
        let mut app = open(false);
        app.on_event(key(KeyCode::Down));
        assert!(app.on_event(key(KeyCode::Char('x'))).is_empty());
        assert!(
            app.notice
                .as_deref()
                .unwrap_or_default()
                .contains("may not")
        );

        let mut app = open(true);
        // Not ourselves.
        app.on_event(key(KeyCode::Char('x')));
        assert!(matches!(
            app.overlays.get::<RoomInfo>().unwrap().mode,
            InfoMode::List
        ));
        app.on_event(key(KeyCode::Down));
        assert!(app.on_event(key(KeyCode::Char('x'))).is_empty());
        let commands = app.on_event(key(KeyCode::Char('y')));
        assert!(
            matches!(&commands[..], [Command::Kick { user_id, .. }] if user_id == "@amy:x"),
            "{commands:?}"
        );
    }

    #[test]
    fn core_says_who_may_be_removed_banned_and_let_back_and_the_dialog_words_why_not() {
        let mut app = open(true);
        let with = |members: Vec<RoomMember>, can_kick| {
            Update::RoomDetails(RoomDetails {
                members,
                can_kick,
                ..details(true)
            })
        };
        let banned = RoomMember {
            banned: true,
            ..member("@eve:x", "Eve", "")
        };
        app.tell(with(
            vec![
                member("@me:x", "Me", "admin"),
                member("@ann:x", "Ann", "admin"),
                banned,
            ],
            true,
        ));
        let press = |app: &mut App, row, action| {
            let mut commands = Vec::new();
            app.room_info_action(InfoAction::Select(row), &mut commands);
            app.room_info_action(action, &mut commands);
            commands
        };
        // As high as we are: neither removed nor banned.
        for action in [InfoAction::Kick, InfoAction::Ban] {
            assert!(press(&mut app, 1, action.clone()).is_empty());
            assert_eq!(
                app.notice.take().as_deref(),
                Some(match action {
                    InfoAction::Kick => "You may not remove Ann: their role is as high as yours.",
                    _ => "You may not ban Ann: their role is as high as yours.",
                })
            );
            assert!(matches!(app.room_info().unwrap().mode, InfoMode::List));
        }
        // Yourself: no chat, no verification.
        assert!(press(&mut app, 0, InfoAction::Verify).is_empty());
        assert_eq!(
            app.notice.take().as_deref(),
            Some("Choose someone else in the list first.")
        );
        // The ban level alone does not let anyone back.
        app.tell(with(
            app.room_info().unwrap().details.clone().unwrap().members,
            false,
        ));
        assert!(press(&mut app, 2, InfoAction::Unban).is_empty());
        assert_eq!(
            app.notice.take().as_deref(),
            Some("You may not lift bans in this room.")
        );
        // With the kick level too, it does, at once.
        app.tell(with(
            app.room_info().unwrap().details.clone().unwrap().members,
            true,
        ));
        let commands = press(&mut app, 2, InfoAction::Unban);
        assert!(
            matches!(&commands[..], [Command::Unban { user_id, .. }] if user_id == "@eve:x"),
            "{commands:?}"
        );
    }

    #[test]
    fn leaving_closes_the_room() {
        let mut app = open(false);
        app.state.open_room = Some("!a".into());
        app.on_event(key(KeyCode::Char('L')));
        let commands = app.on_event(key(KeyCode::Char('y')));
        assert!(matches!(&commands[..], [Command::Leave { room }] if room == "!a"));
        assert!(!app.overlays.is_open::<RoomInfo>());
        assert_eq!(app.state.open_room, None);
    }

    #[test]
    fn a_room_left_takes_its_drafts_along_and_its_text_from_the_box() {
        let mut app = open(false);
        app.state
            .drafts
            .keep(&RoomKey::from("!a"), Some("$root"), "to the thread");
        app.state.open_room = Some("!a".into());
        app.composer.set("to the room");
        app.on_event(key(KeyCode::Char('L')));
        app.on_event(key(KeyCode::Char('y')));
        assert!(app.composer.is_empty());
        let (_, drafts) = app.session_state();
        assert!(drafts.is_empty(), "{drafts:?}");
        assert!(
            app.take_effects()
                .iter()
                .any(|effect| matches!(effect, crate::app::Effect::SaveState))
        );
    }

    #[test]
    fn m_starts_a_direct_chat_with_the_selected_member() {
        let mut app = open(false);
        app.on_event(key(KeyCode::Down));
        let commands = app.on_event(key(KeyCode::Char('m')));
        // From the room's account, whichever room is open.
        let owner = app
            .state
            .rooms
            .iter()
            .find(|room| room.id == "!a")
            .map(|room| room.account);
        assert!(
            matches!(
                &commands[..],
                [Command::To { account, command }]
                    if Some(*account) == owner
                        && matches!(&**command, Command::StartDm { user_id } if user_id == "@amy:x")
            ),
            "{commands:?}"
        );
    }

    #[test]
    fn a_topic_keeps_the_lines_its_field_does_not_show() {
        let topic = "Lunch, dayly\nBe kind\nhttps://x.org";
        let mut app = open(true);
        app.tell(Update::RoomDetails(RoomDetails {
            topic: topic.into(),
            ..details(true)
        }));
        // Only looked at: nothing is sent.
        app.on_event(key(KeyCode::Char('t')));
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        app.on_event(key(KeyCode::Char('t')));
        type_text(&mut app, "!");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::SetTopic { topic, .. }]
                if topic == "Lunch, dayly!\nBe kind\nhttps://x.org"),
            "{commands:?}"
        );
        assert_eq!(topic_changed("One", String::new()), Some(String::new()));
        assert_eq!(topic_changed(topic, String::new()), Some(String::new()));
        assert_eq!(topic_changed("", "New".into()), Some("New".into()));
        assert_eq!(topic_changed("", String::new()), None);
    }
}
