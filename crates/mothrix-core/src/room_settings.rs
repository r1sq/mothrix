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
