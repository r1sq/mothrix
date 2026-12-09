// SPDX-License-Identifier: MPL-2.0

//! A room's settings: who may join, who can read its history, encryption,
//! what each role may do (the power levels), and the members' roles; with
//! the rules of who may change what, so that every front end offers the
//! same. The server has the last word: these only keep from offering what
//! it would refuse.

use serde::{Deserialize, Serialize};

/// The level of a room's creator from room version 12 on: above anyone's.
pub const CREATOR: i64 = i64::MAX;
pub const MODERATOR: i64 = 50;
pub const ADMIN: i64 = 100;

/// Who may join the room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Joining {
    /// Only who is invited.
    #[default]
    Invite,
    /// Anyone may ask; a member lets them in.
    Knock,
    /// Anyone who finds it.
    Public,
    /// Members of certain spaces (set by another client).
    Restricted,
    /// A rule this build does not know.
    Other,
}

impl Joining {
    /// What mothrix sets.
    pub const CHOICES: [Self; 3] = [Self::Invite, Self::Knock, Self::Public];

    pub fn label(self) -> &'static str {
        match self {
            Self::Invite => "only who is invited",
            Self::Knock => "who asks, once let in",
            Self::Public => "anyone",
            Self::Restricted => "members of its spaces",
            Self::Other => "another rule",
        }
    }
}

/// Who can read the messages of the room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum History {
    /// Members, all of it (also from before they came).
    #[default]
    Shared,
    /// Members, from when they were invited.
    Invited,
    /// Members, from when they joined.
    Joined,
    /// Anyone, without joining.
    Anyone,
}

impl History {
    pub const CHOICES: [Self; 4] = [Self::Shared, Self::Invited, Self::Joined, Self::Anyone];

    pub fn label(self) -> &'static str {
        match self {
            Self::Shared => "members, all of it",
            Self::Invited => "members, since their invitation",
            Self::Joined => "members, since they joined",
            Self::Anyone => "anyone, without joining",
        }
    }
}

/// What a level is needed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// The level of whom no other is given: what a new member is.
    UsersDefault,
    /// Writing messages.
    Send,
    /// Reacting to messages.
    React,
    /// Deleting one's own messages.
    DeleteOwn,
    /// Mentioning the whole room (@room), which notifies everyone.
    NotifyEveryone,
    Invite,
    Kick,
    Ban,
    /// Deleting other people's messages.
    Redact,
    Name,
    Topic,
    Avatar,
    /// The room's main address.
    Address,
    Pin,
    /// Who may join.
    Joining,
    /// Who can read the history.
    History,
    Encryption,
    /// Which servers' people may take part (the server ACL).
    Servers,
    /// Replacing the room with one of a newer room version.
    Upgrade,
    /// Roles and these permissions.
    Permissions,
    /// Every other setting of the room.
    OtherSettings,
}

impl Permission {
    pub const ALL: [Self; 21] = [
        Self::Send,
        Self::React,
        Self::DeleteOwn,
        Self::NotifyEveryone,
        Self::Invite,
        Self::Kick,
        Self::Ban,
        Self::Redact,
        Self::Pin,
        Self::Name,
        Self::Topic,
        Self::Avatar,
        Self::Address,
        Self::Joining,
        Self::History,
        Self::Encryption,
        Self::Servers,
        Self::Upgrade,
        Self::Permissions,
        Self::OtherSettings,
        Self::UsersDefault,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::UsersDefault => "Default role",
            Self::Send => "Write messages",
            Self::React => "React to messages",
            Self::DeleteOwn => "Delete own messages",
            Self::NotifyEveryone => "Notify everyone (@room)",
            Self::Invite => "Invite people",
            Self::Kick => "Remove people",
            Self::Ban => "Ban people",
            Self::Redact => "Delete others' messages",
            Self::Name => "Change the name",
            Self::Topic => "Change the topic",
            Self::Avatar => "Change the picture",
            Self::Address => "Change the address",
            Self::Pin => "Pin messages",
            Self::Joining => "Change who may join",
            Self::History => "Change who reads the history",
            Self::Encryption => "Turn on encryption",
            Self::Servers => "Ban or allow servers",
            Self::Upgrade => "Upgrade the room",
            Self::Permissions => "Change roles and permissions",
            Self::OtherSettings => "Change other settings",
        }
    }
}

/// A permission and the level it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Level {
    pub permission: Permission,
    pub level: i64,
}

/// What the room settings show, and what decides what we may change.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomSettings {
    pub joining: Joining,
    pub history: History,
    pub encrypted: bool,
    /// Ours; [`CREATOR`] for a creator of the room (version 12 on).
    pub own_level: i64,
    /// One for each of [`Permission::ALL`].
    pub levels: Vec<Level>,
}

impl RoomSettings {
    /// The level `permission` needs (0 where it is not known).
    pub fn level(&self, permission: Permission) -> i64 {
        self.levels
            .iter()
            .find(|level| level.permission == permission)
            .map_or(0, |level| level.level)
    }

    fn may(&self, permission: Permission) -> bool {
        self.own_level >= self.level(permission)
    }

    pub fn may_change_joining(&self) -> bool {
        self.may(Permission::Joining)
    }

    pub fn may_change_history(&self) -> bool {
        self.may(Permission::History)
    }

    /// Encryption can be turned on, never off.
    pub fn may_encrypt(&self) -> bool {
        !self.encrypted && self.may(Permission::Encryption)
    }

    /// The levels we may set `permission` to, lowest first; only its own
    /// where we may not change it. Nobody gives a permission a level above
    /// their own, nor changes one that is above it. The default role is
    /// the level of everyone without one of their own, members there now
    /// too: it is never raised here (that would make them all moderators
    /// at once), only put back to 0.
    pub fn permission_choices(&self, permission: Permission) -> Vec<i64> {
        let now = self.level(permission);
        if !self.may(Permission::Permissions) || now > self.own_level {
            return vec![now];
        }
        if permission == Permission::UsersDefault {
            return self.choices(&[0], now);
        }
        self.choices(
            &[self.level(Permission::UsersDefault), MODERATOR, ADMIN],
            now,
        )
    }

    /// The levels we may give a member who is at `level` now, lowest
    /// first: member, moderator, admin, none above our own. Only theirs
    /// where we may not: someone as high as we are, or a creator, keeps
    /// it. Our own we may only lower.
    pub fn role_choices(&self, level: i64, own: bool) -> Vec<i64> {
        let above_us = if own { false } else { level >= self.own_level };
        if !self.may(Permission::Permissions) || above_us || level == CREATOR {
            return vec![level];
        }
        let choices = self.choices(
            &[self.level(Permission::UsersDefault), MODERATOR, ADMIN],
            level,
        );
        if own {
            choices
                .into_iter()
                .filter(|choice| *choice <= level)
                .collect()
        } else {
            choices
        }
    }

    fn choices(&self, wanted: &[i64], now: i64) -> Vec<i64> {
        let mut choices: Vec<i64> = wanted
            .iter()
            .copied()
            .filter(|level| *level <= self.own_level)
            .chain([now])
            .collect();
        choices.sort_unstable();
        choices.dedup();
        choices
    }

    /// Why giving a member this level cannot be taken back, if it cannot.
    pub fn final_role(&self, new: i64, own: bool) -> Option<&'static str> {
        if own && new < self.own_level {
            Some("you cannot raise yourself again; only someone above you can")
        } else if !own && new >= self.own_level && self.own_level != CREATOR {
            Some("you cannot take it back, they will be as high as you")
        } else {
            None
        }
    }

    /// A member's level in words: "admin", "moderator", "member", "level 20".
    pub fn role_name(&self, level: i64) -> String {
        match level {
            CREATOR => "creator".to_owned(),
            ADMIN => "admin".to_owned(),
            MODERATOR => "moderator".to_owned(),
            level if level == self.level(Permission::UsersDefault) => "member".to_owned(),
            level => format!("level {level}"),
        }
    }

    /// Who a permission's level lets: "everyone", "moderators and up",
    /// "admins", "level 20 and up".
    pub fn who(&self, permission: Permission, level: i64) -> String {
        if permission == Permission::UsersDefault {
            return self.role_name(level);
        }
        match level {
            CREATOR => "creators".to_owned(),
            ADMIN => "admins".to_owned(),
            MODERATOR => "moderators and up".to_owned(),
            level if level <= self.level(Permission::UsersDefault) => "everyone".to_owned(),
            level => format!("level {level} and up"),
        }
    }
}

/// One row of a room's settings as every front end shows it: what it is
/// now, what it may become and what that would mean, all in words, so
/// that they only draw.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Row {
    /// What a change names: "joining", "history", "encryption", or a
    /// permission's name ("send", "ban", …).
    pub key: String,
    pub label: String,
    /// What it is now.
    pub value: String,
    /// What it may be set to, the value it has among them; none where it
    /// may not be changed.
    pub choices: Vec<Choice>,
    /// Said of the row as a whole: why it may not be changed where that
    /// is not for want of a role (set by another app, encryption that is
    /// on), or what any change of it means.
    pub note: Option<String>,
}

/// A value a row may take: what a change sends, and its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    /// The value the row has now: choosing it changes nothing.
    pub current: bool,
    /// What setting it would mean, where its words do not say; none for
    /// the value the row has.
    pub warning: Option<String>,
    /// Whether to ask once more before it is set: it cannot be undone.
    pub ask: bool,
}

impl Choice {
    fn new(value: String, label: &str, current: bool, warning: Option<&str>) -> Self {
        Self {
            value,
            label: label.to_owned(),
            current,
            warning: warning.filter(|_| !current).map(str::to_owned),
            ask: false,
        }
    }
}

impl Joining {
    /// What letting people in this way means, where its words do not say.
    fn warning(self) -> Option<&'static str> {
        (self == Self::Public).then_some("Anyone who knows the room's address can then come in.")
    }
}

impl History {
    /// What letting the history be read this way means, where its words
    /// do not say.
    fn warning(self) -> Option<&'static str> {
        (self == Self::Anyone).then_some("Its messages can then be read without joining.")
    }
}

impl RoomSettings {
    /// Every row: who may join, who reads the history, encryption, then
    /// each permission.
    pub fn rows(&self) -> Vec<Row> {
        let name = |value: &dyn erased::Named| value.name();
        let known_joining = Joining::CHOICES.contains(&self.joining);
        let mut rows = vec![
            Row {
                key: "joining".into(),
                label: "Who may join".into(),
                value: self.joining.label().into(),
                choices: if self.may_change_joining() && known_joining {
                    Joining::CHOICES
                        .iter()
                        .map(|joining| {
                            let current = *joining == self.joining;
                            Choice::new(name(joining), joining.label(), current, joining.warning())
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                note: (self.may_change_joining() && !known_joining)
                    .then(|| "Set by another app; mothrix leaves it as it is.".into()),
            },
            Row {
                key: "history".into(),
                label: "Who can read the history".into(),
                value: self.history.label().into(),
                choices: if self.may_change_history() {
                    History::CHOICES
                        .iter()
                        .map(|history| {
                            let current = *history == self.history;
                            Choice::new(name(history), history.label(), current, history.warning())
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                note: self
                    .may_change_history()
                    .then(|| "A change counts for messages from now on.".into()),
            },
            Row {
                key: "encryption".into(),
                label: "Encryption".into(),
                value: if self.encrypted { "on" } else { "off" }.into(),
                choices: if self.may_encrypt() {
                    let on = Choice::new(
                        "on".into(),
                        "on",
                        false,
                        Some(
                            "It cannot be turned off again, and bridges and bots may no \
                             longer read the room.",
                        ),
                    );
                    vec![
                        Choice::new("off".into(), "off", true, None),
                        Choice { ask: true, ..on },
                    ]
                } else {
                    Vec::new()
                },
                note: self
                    .encrypted
                    .then(|| "Encryption cannot be turned off.".into()),
            },
        ];
        for permission in Permission::ALL {
            let choices = self.permission_choices(permission);
            let now = self.level(permission);
            rows.push(Row {
                key: name(&permission),
                label: permission.label().into(),
                value: self.who(permission, now),
                choices: if choices.len() > 1 {
                    choices
                        .iter()
                        .map(|level| {
                            let label = self.who(permission, *level);
                            Choice::new(level.to_string(), &label, *level == now, None)
                        })
                        .collect()
                } else {
                    Vec::new()
                },
                note: None,
            });
        }
        rows
    }

    /// The command that gives row `key` the value `value` in room
    /// `room_id`, where that is one it may take; none for the value it has.
    pub fn change(&self, room_id: &str, key: &str, value: &str) -> Option<crate::matrix::Command> {
        use crate::matrix::Command;
        let row = self.rows().into_iter().find(|row| row.key == key)?;
        if !row.choices.iter().any(|choice| choice.value == value) {
            return None;
        }
        let room_id = room_id.to_owned();
        fn parse<T: serde::de::DeserializeOwned>(value: &str) -> Option<T> {
            serde_json::from_value(serde_json::Value::from(value)).ok()
        }
        match key {
            "joining" => parse(value)
                .filter(|joining| *joining != self.joining)
                .map(|joining| Command::SetJoining { room_id, joining }),
            "history" => parse(value)
                .filter(|history| *history != self.history)
                .map(|history| Command::SetHistory { room_id, history }),
            "encryption" => {
                (value == "on" && !self.encrypted).then_some(Command::EnableEncryption { room_id })
            }
            _ => {
                let permission: Permission = parse(key)?;
                let level: i64 = value.parse().ok()?;
                (level != self.level(permission)).then_some(Command::SetPermission {
                    room_id,
                    permission,
                    level,
                })
            }
        }
    }

    /// What a member at `level` may be made by us, in words, with what
    /// cannot be undone about each; none where we may not change it.
    pub fn roles(&self, level: i64, own: bool) -> Vec<RoleChoice> {
        let choices = self.role_choices(level, own);
        if choices.len() < 2 {
            return Vec::new();
        }
        choices
            .into_iter()
            .map(|choice| RoleChoice {
                level: choice,
                label: self.role_name(choice),
                warning: (choice != level)
                    .then(|| self.final_role(choice, own))
                    .flatten()
                    .map(str::to_owned),
            })
            .collect()
    }
}

/// A role a member may be given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct RoleChoice {
    pub level: i64,
    pub label: String,
    /// Why it cannot be taken back, where it cannot.
    pub warning: Option<String>,
}

/// The names the settings' values have in JSON ("invite", "send").
mod erased {
    pub trait Named {
        fn name(&self) -> String;
    }

    impl<T: serde::Serialize> Named for T {
        fn name(&self) -> String {
            serde_json::to_value(self)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        }
    }
}

/// The next of `choices` after `now` (before it, going back), round; the
/// first where `now` is none of them.
pub fn step<T: PartialEq + Copy>(choices: &[T], now: T, forward: bool) -> T {
    let count = choices.len();
    match choices.iter().position(|choice| *choice == now) {
        Some(at) if forward => choices[(at + 1) % count],
        Some(at) => choices[(at + count - 1) % count],
        None => choices[0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(own: i64) -> RoomSettings {
        let levels = Permission::ALL
            .into_iter()
            .map(|permission| Level {
                permission,
                level: match permission {
                    Permission::UsersDefault | Permission::Send => 0,
                    Permission::Invite | Permission::Pin => 0,
                    Permission::Kick | Permission::Ban | Permission::Redact => 50,
                    _ => 100,
                },
            })
            .collect();
        RoomSettings {
            own_level: own,
            levels,
            ..RoomSettings::default()
        }
    }

    #[test]
    fn an_admin_sets_any_permission_and_role_up_to_their_own() {
        let admin = settings(ADMIN);
        assert_eq!(admin.permission_choices(Permission::Kick), [0, 50, 100]);
        assert_eq!(admin.role_choices(0, false), [0, 50, 100]);
        assert_eq!(admin.role_choices(50, false), [0, 50, 100]);
        // Another admin keeps it; our own we may only lower.
        assert_eq!(admin.role_choices(100, false), [100]);
        assert_eq!(admin.role_choices(100, true), [0, 50, 100]);
        assert!(admin.may_change_joining() && admin.may_encrypt());
        assert_eq!(
            admin.final_role(100, false),
            Some("you cannot take it back, they will be as high as you")
        );
        assert!(admin.final_role(50, true).is_some());
        assert_eq!(admin.final_role(50, false), None);
    }

    #[test]
    fn the_rows_say_in_words_what_may_be_changed_and_a_choice_becomes_a_command() {
        use crate::matrix::Command;
        let admin = settings(ADMIN);
        let rows = admin.rows();
        assert_eq!(rows.len(), 3 + Permission::ALL.len());
        let joining = &rows[0];
        assert_eq!(joining.value, "only who is invited");
        assert_eq!(
            joining
                .choices
                .iter()
                .map(|c| c.value.as_str())
                .collect::<Vec<_>>(),
            ["invite", "knock", "public"]
        );
        let kick = rows.iter().find(|row| row.key == "kick").unwrap();
        assert_eq!(kick.value, "moderators and up");
        assert_eq!(kick.choices.len(), 3);
        assert!(matches!(
            admin.change("!r", "joining", "public"),
            Some(Command::SetJoining { room_id, joining: Joining::Public }) if room_id == "!r"
        ));
        assert!(matches!(
            admin.change("!r", "kick", "100"),
            Some(Command::SetPermission {
                permission: Permission::Kick,
                level: 100,
                ..
            })
        ));
        assert!(matches!(
            admin.change("!r", "encryption", "on"),
            Some(Command::EnableEncryption { .. })
        ));
        // What it is already, or what is not offered: nothing.
        assert!(admin.change("!r", "kick", "50").is_none());
        assert!(admin.change("!r", "kick", "75").is_none());
        assert!(admin.change("!r", "flying", "on").is_none());
        // A moderator is shown the values, and offered none.
        let moderator = settings(MODERATOR);
        assert!(moderator.rows().iter().all(|row| row.choices.is_empty()));
        assert!(moderator.change("!r", "joining", "public").is_none());
        // Roles: what giving one means is said.
        let roles = admin.roles(0, false);
        assert_eq!(
            roles.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(),
            ["member", "moderator", "admin"]
        );
        assert!(roles[2].warning.is_some() && roles[1].warning.is_none());
        assert!(admin.roles(100, false).is_empty());
    }

    #[test]
    fn the_rows_say_what_a_choice_means_and_which_to_ask_about() {
        let row = |settings: &RoomSettings, key: &str| {
            settings
                .rows()
                .into_iter()
                .find(|row| row.key == key)
                .unwrap()
        };
        let choice = |row: &Row, value: &str| {
            row.choices
                .iter()
                .find(|choice| choice.value == value)
                .unwrap()
                .clone()
        };
        let admin = settings(ADMIN);
        // Who may join: anyone is said to mean anyone; nothing is asked.
        let joining = row(&admin, "joining");
        assert!(choice(&joining, "invite").current);
        assert_eq!(choice(&joining, "invite").warning, None);
        assert_eq!(choice(&joining, "knock").warning, None);
        let public = choice(&joining, "public");
        assert!(public.warning.as_deref().unwrap().contains("address"));
        assert!(!public.ask && !public.current);
        assert_eq!(joining.note, None);
        // The history: a change counts from now on; anyone is said.
        let history = row(&admin, "history");
        assert!(history.note.as_deref().unwrap().contains("from now on"));
        assert!(
            choice(&history, "anyone")
                .warning
                .unwrap()
                .contains("without joining")
        );
        assert_eq!(choice(&history, "joined").warning, None);
        // Encryption: only "on" warns, and is asked about; "off" is as it is.
        let encryption = row(&admin, "encryption");
        let off = choice(&encryption, "off");
        assert!(off.current && !off.ask && off.warning.is_none());
        let on = choice(&encryption, "on");
        assert!(on.ask && on.warning.unwrap().contains("cannot be turned off"));
        // Permissions: the level they need now is the current choice.
        let kick = row(&admin, "kick");
        assert!(choice(&kick, "50").current && !choice(&kick, "100").current);
        assert!(kick.choices.iter().all(|c| !c.ask && c.warning.is_none()));
        // What is already the room's warns of nothing.
        let open = RoomSettings {
            joining: Joining::Public,
            history: History::Anyone,
            ..settings(ADMIN)
        };
        assert_eq!(choice(&row(&open, "joining"), "public").warning, None);
        assert_eq!(choice(&row(&open, "history"), "anyone").warning, None);
        // Rows that cannot be changed say why, where it is not the role.
        let encrypted = RoomSettings {
            encrypted: true,
            ..settings(ADMIN)
        };
        let encryption = row(&encrypted, "encryption");
        assert!(encryption.choices.is_empty());
        assert_eq!(
            encryption.note.as_deref(),
            Some("Encryption cannot be turned off.")
        );
        let restricted = RoomSettings {
            joining: Joining::Restricted,
            ..settings(ADMIN)
        };
        let joining = row(&restricted, "joining");
        assert!(joining.choices.is_empty());
        assert!(joining.note.unwrap().contains("another app"));
        let moderator = settings(MODERATOR);
        assert!(moderator.rows().iter().all(|row| row.note.is_none()));
    }

    #[test]
    fn a_moderator_changes_nothing_that_needs_more() {
        let moderator = settings(MODERATOR);
        assert_eq!(moderator.permission_choices(Permission::Kick), [50]);
        assert_eq!(moderator.role_choices(0, false), [0]);
        assert!(!moderator.may_change_joining() && !moderator.may_encrypt());
        // Where the room lets moderators change permissions: none above 50.
        let mut room = settings(MODERATOR);
        room.levels
            .iter_mut()
            .find(|level| level.permission == Permission::Permissions)
            .unwrap()
            .level = 50;
        assert_eq!(room.permission_choices(Permission::Send), [0, 50]);
        assert_eq!(room.permission_choices(Permission::Name), [100]);
        assert_eq!(room.role_choices(0, false), [0, 50]);
    }

    #[test]
    fn a_creator_is_above_everyone_and_keeps_it() {
        let creator = settings(CREATOR);
        assert_eq!(creator.role_choices(100, false), [0, 50, 100]);
        assert_eq!(creator.role_choices(CREATOR, true), [CREATOR]);
        assert_eq!(creator.final_role(100, false), None);
        assert_eq!(creator.role_name(CREATOR), "creator");
    }

    #[test]
    fn the_default_role_is_never_raised_only_put_back() {
        let mut room = settings(ADMIN);
        assert_eq!(room.permission_choices(Permission::UsersDefault), [0]);
        room.levels
            .iter_mut()
            .find(|level| level.permission == Permission::UsersDefault)
            .unwrap()
            .level = 20;
        assert_eq!(room.permission_choices(Permission::UsersDefault), [0, 20]);
    }

    #[test]
    fn levels_in_words() {
        let room = settings(ADMIN);
        assert_eq!(room.role_name(0), "member");
        assert_eq!(room.role_name(20), "level 20");
        assert_eq!(room.who(Permission::Send, 0), "everyone");
        assert_eq!(room.who(Permission::Kick, 50), "moderators and up");
        assert_eq!(room.who(Permission::Name, 100), "admins");
        assert_eq!(room.who(Permission::UsersDefault, 0), "member");
        assert_eq!(step(&[1, 2, 3], 3, true), 1);
        assert_eq!(step(&[1, 2, 3], 1, false), 3);
        assert_eq!(step(&[1, 2, 3], 9, true), 1);
    }
}
