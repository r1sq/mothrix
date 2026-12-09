// SPDX-License-Identifier: MPL-2.0

//! The rules about one member of a room, alike in every front end: what
//! can be done to them from the room's info ([`offered`]; why not,
//! [`refused`]), and what is asked before it is done ([`question`]).
//! Matrix's rules of who may do what decide: removing someone needs the
//! room's level for it and a level above theirs, banning the same with
//! the ban level, and letting someone back is the removal of a ban, so it
//! needs both levels and one above theirs. Nobody is above a creator. The
//! server has the last word: these only keep from offering what it would
//! refuse.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::model::{RoomDetails, RoomMember};

/// What may be done to a member.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// A direct chat with them.
    Message,
    /// Emoji verification with them.
    Verify,
    /// Another role (power level).
    Role,
    /// Removing them from the room (a kick; an invitation taken back).
    Remove,
    Ban,
    /// Lifting their ban.
    LetBack,
}

impl Act {
    pub const ALL: [Self; 6] = [
        Self::Message,
        Self::Verify,
        Self::Role,
        Self::Remove,
        Self::Ban,
        Self::LetBack,
    ];
}

/// What may be done to a member ([`offered`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Offered {
    pub message: bool,
    pub verify: bool,
    pub role: bool,
    pub remove: bool,
    pub ban: bool,
    pub let_back: bool,
}

impl Offered {
    pub fn has(self, act: Act) -> bool {
        match act {
            Act::Message => self.message,
            Act::Verify => self.verify,
            Act::Role => self.role,
            Act::Remove => self.remove,
            Act::Ban => self.ban,
            Act::LetBack => self.let_back,
        }
    }
}

/// Why something may not be done to a member; each front end words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The room does not let us: our level is below what it needs (for a
    /// role: there is no other we may give them).
    NotAllowed,
    /// They are we.
    Yourself,
    /// They are banned: only letting them back applies.
    Banned,
    /// They are not banned: there is nothing to let back.
    NotBanned,
    /// Their level is as high as ours or higher (a creator's is).
    Above,
}

/// Why `act` may not be done to `member` in the room of `details` by
/// `own` (our user id there); none where it may.
pub fn refused(details: &RoomDetails, member: &RoomMember, own: &str, act: Act) -> Option<Refusal> {
    let yourself = member.user_id == own;
    let above = member.level >= details.settings.own_level;
    match act {
        Act::Message | Act::Verify => yourself.then_some(Refusal::Yourself),
        Act::Role => (member.banned
            || details.settings.role_choices(member.level, yourself).len() < 2)
            .then_some(Refusal::NotAllowed),
        Act::Remove | Act::Ban => {
            let right = if act == Act::Remove {
                details.can_kick
            } else {
                details.can_ban
            };
            if member.banned {
                Some(Refusal::Banned)
            } else if !right {
                Some(Refusal::NotAllowed)
            } else if yourself {
                Some(Refusal::Yourself)
            } else if above {
                Some(Refusal::Above)
            } else {
                None
            }
        }
        Act::LetBack => {
            if !(details.can_ban && details.can_kick) {
                Some(Refusal::NotAllowed)
            } else if !member.banned {
                Some(Refusal::NotBanned)
            } else if above {
                Some(Refusal::Above)
            } else {
                None
            }
        }
    }
}

/// What may be done to `member` in the room of `details` by `own`.
pub fn offered(details: &RoomDetails, member: &RoomMember, own: &str) -> Offered {
    let may = |act| refused(details, member, own, act).is_none();
    Offered {
        message: may(Act::Message),
        verify: may(Act::Verify),
        role: may(Act::Role),
        remove: may(Act::Remove),
        ban: may(Act::Ban),
        let_back: may(Act::LetBack),
    }
}

/// What is asked before something is done to a member, in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Question {
    pub title: String,
    /// What follows from it, where the title does not say.
    pub detail: Option<String>,
    /// The answer that does it.
    pub yes: String,
}

/// What to ask before `act` is done to the member called `name`; none
/// where it is done at once. A role is asked about by its choice
/// (`RoomSettings::roles`).
pub fn question(act: Act, name: &str) -> Option<Question> {
    match act {
        Act::Remove => Some(Question {
            title: format!("Remove {name} from this room?"),
            detail: None,
            yes: "Remove".into(),
        }),
        Act::Ban => Some(Question {
            title: format!("Ban {name}?"),
            detail: Some("They cannot come back until unbanned.".into()),
            yes: "Ban".into(),
        }),
        Act::Message | Act::Verify | Act::Role | Act::LetBack => None,
    }
}

/// The questions to ask before what `offered` offers, by what they are
/// asked before.
pub fn questions(offered: Offered, name: &str) -> BTreeMap<Act, Question> {
    Act::ALL
        .into_iter()
        .filter(|act| offered.has(*act))
        .filter_map(|act| Some((act, question(act, name)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::room_settings::{ADMIN, CREATOR, Level, MODERATOR, Permission, RoomSettings};

    /// A room where we are at `own`; kicking and banning need a
    /// moderator, roles an admin.
    fn room(own: i64) -> RoomDetails {
        let levels = Permission::ALL
            .into_iter()
            .map(|permission| Level {
                permission,
                level: match permission {
                    Permission::Kick | Permission::Ban => MODERATOR,
                    Permission::Permissions => ADMIN,
                    _ => 0,
                },
            })
            .collect();
        RoomDetails {
            can_kick: own >= MODERATOR,
            can_ban: own >= MODERATOR,
            settings: RoomSettings {
                own_level: own,
                levels,
                ..RoomSettings::default()
            },
            ..RoomDetails::default()
        }
    }

    fn member(id: &str, level: i64) -> RoomMember {
        RoomMember {
            user_id: id.into(),
            name: id.trim_start_matches('@').into(),
            level,
            ..RoomMember::default()
        }
    }

    const ME: &str = "@me:x";

    #[test]
    fn an_admin_may_do_all_to_someone_below_but_let_back_who_is_not_banned() {
        let can = offered(&room(ADMIN), &member("@amy:x", 0), ME);
        assert_eq!(
            can,
            Offered {
                message: true,
                verify: true,
                role: true,
                remove: true,
                ban: true,
                let_back: false,
            }
        );
        assert_eq!(
            refused(&room(ADMIN), &member("@amy:x", 0), ME, Act::LetBack),
            Some(Refusal::NotBanned)
        );
    }

    #[test]
    fn yourself_is_neither_messaged_verified_removed_nor_banned() {
        let details = room(ADMIN);
        let me = member(ME, ADMIN);
        let can = offered(&details, &me, ME);
        assert!(!can.message && !can.verify && !can.remove && !can.ban && !can.let_back);
        // One's own role may only be lowered: that is offered.
        assert!(can.role);
        assert_eq!(
            refused(&details, &me, ME, Act::Remove),
            Some(Refusal::Yourself)
        );
        assert_eq!(
            refused(&details, &me, ME, Act::Message),
            Some(Refusal::Yourself)
        );
    }

    #[test]
    fn nobody_at_or_above_our_level_is_removed_or_banned() {
        let details = room(MODERATOR);
        for level in [MODERATOR, ADMIN, CREATOR] {
            let them = member("@amy:x", level);
            assert_eq!(
                refused(&details, &them, ME, Act::Remove),
                Some(Refusal::Above)
            );
            assert_eq!(refused(&details, &them, ME, Act::Ban), Some(Refusal::Above));
            let can = offered(&details, &them, ME);
            assert!(can.message && can.verify && !can.role);
        }
        // A creator is above everyone else, and another creator too.
        let ours = room(CREATOR);
        assert!(offered(&ours, &member("@amy:x", ADMIN), ME).ban);
        assert!(!offered(&ours, &member("@ann:x", CREATOR), ME).ban);
    }

    #[test]
    fn the_kick_level_without_the_ban_level_removes_and_does_not_ban() {
        let mut details = room(MODERATOR);
        details.can_ban = false;
        let amy = member("@amy:x", 0);
        let can = offered(&details, &amy, ME);
        assert!(can.remove && !can.ban);
        assert_eq!(
            refused(&details, &amy, ME, Act::Ban),
            Some(Refusal::NotAllowed)
        );
        // Below the kick level too: nothing of it.
        let member_level = room(0);
        let can = offered(&member_level, &amy, ME);
        assert!(can.message && can.verify && !can.remove && !can.ban && !can.role);
    }

    #[test]
    fn letting_back_needs_the_ban_and_the_kick_level_and_a_level_above_theirs() {
        let banned = |level| RoomMember {
            banned: true,
            ..member("@eve:x", level)
        };
        let details = room(MODERATOR);
        let can = offered(&details, &banned(0), ME);
        assert!(can.let_back && !can.remove && !can.ban && !can.role);
        assert_eq!(
            refused(&details, &banned(0), ME, Act::Remove),
            Some(Refusal::Banned)
        );
        // The ban level alone does not lift a ban.
        let mut ban_only = room(MODERATOR);
        ban_only.can_kick = false;
        assert_eq!(
            refused(&ban_only, &banned(0), ME, Act::LetBack),
            Some(Refusal::NotAllowed)
        );
        // Nor the kick level alone.
        let mut kick_only = room(MODERATOR);
        kick_only.can_ban = false;
        assert!(!offered(&kick_only, &banned(0), ME).let_back);
        // A banned admin is let back only by someone above them.
        assert_eq!(
            refused(&details, &banned(ADMIN), ME, Act::LetBack),
            Some(Refusal::Above)
        );
        assert!(offered(&room(CREATOR), &banned(ADMIN), ME).let_back);
    }

    #[test]
    fn an_invited_one_is_removed_banned_and_given_a_role_like_a_member() {
        let invited = RoomMember {
            invited: true,
            ..member("@ben:x", 0)
        };
        let can = offered(&room(ADMIN), &invited, ME);
        assert!(can.remove && can.ban && can.role && can.message && can.verify);
    }

    #[test]
    fn removing_and_banning_are_asked_about_the_rest_is_done_at_once() {
        let can = offered(&room(ADMIN), &member("@amy:x", 0), ME);
        let asked = questions(can, "Amy");
        assert_eq!(
            asked.keys().copied().collect::<Vec<_>>(),
            [Act::Remove, Act::Ban]
        );
        assert_eq!(asked[&Act::Remove].title, "Remove Amy from this room?");
        assert_eq!(asked[&Act::Ban].yes, "Ban");
        assert_eq!(question(Act::LetBack, "Eve"), None);
        // Only about what is offered.
        let can = offered(&room(0), &member("@amy:x", 0), ME);
        assert!(questions(can, "Amy").is_empty());
        let json = serde_json::to_value(questions(
            offered(&room(ADMIN), &member("@amy:x", 0), ME),
            "Amy",
        ))
        .unwrap();
        assert_eq!(json["remove"]["yes"], "Remove");
        assert_eq!(
            json["ban"]["detail"],
            "They cannot come back until unbanned."
        );
    }
}
