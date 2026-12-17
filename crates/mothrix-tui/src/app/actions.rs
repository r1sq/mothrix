// SPDX-License-Identifier: MPL-2.0

//! What can be done to the selected message: one list that the strip of
//! buttons shows, the keys look up and [`App::on_bar`] checks, so that a
//! button, its key and what happens cannot disagree.

use super::*;
use crate::features::Features;
use crate::keys::Act;

/// One thing that can be done to the selected message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageAction {
    pub action: BarAction,
    /// What its key is given to (`keys::BINDINGS`).
    pub act: Act,
    /// Its key as shown before the label; none where it has none.
    pub key: Option<String>,
    pub label: &'static str,
}

impl App {
    /// What can be done to `item` right now, in the order the strip shows.
    pub fn message_actions(&self, item: &Item) -> Vec<MessageAction> {
        use BarAction as A;
        let features = self
            .state
            .open_room
            .as_ref()
            .map_or(Features::ALL, |room| self.state.room_features(room));
        let shown = crate::message::Shown::of(self.state.open_thread.as_deref());
        let can = crate::message::offered(item, shown, features);
        let mut actions = Vec::new();
        let mut offer = |wanted: bool, action: BarAction, act: Act, label: &'static str| {
            if wanted {
                actions.push(MessageAction {
                    action,
                    act,
                    key: self.keymap.short(act),
                    label,
                });
            }
        };
        offer(can.reply, A::Reply, Act::Reply, "Reply");
        offer(can.react, A::React, Act::React, "React");
        offer(can.edit, A::Edit, Act::Edit, "Edit");
        offer(can.delete, A::Delete, Act::Delete, "Delete");
        offer(can.open_media, A::Open, Act::Open, "Open");
        offer(can.open_link, A::Open, Act::Open, "Open link");
        offer(can.copy, A::Copy, Act::Copy, "Copy");
        offer(can.select, A::SelectText, Act::SelectText, "Select");
        offer(can.copy_code, A::CopyCode, Act::CopyCode, "Copy code");
        // Whether there is more of it to show is the layout's to say.
        let expanded = self.expanded.contains(&item.event_id);
        offer(
            crate::ui::can_expand(self, item),
            A::Expand,
            Act::Expand,
            if expanded { "Less" } else { "More" },
        );
        offer(
            can.pin,
            A::Pin,
            Act::PinMessage,
            if item.pinned { "Unpin" } else { "Pin" },
        );
        offer(can.forward, A::Forward, Act::Forward, "Forward");
        offer(can.thread, A::Thread, Act::Thread, "Thread");
        offer(can.history, A::History, Act::Edits, "Edits");
        offer(can.quoted, A::Quoted, Act::Quoted, "Quoted");
        offer(can.remind, A::Remind, Act::Remind, "Remind me");
        offer(can.vote, A::Vote, Act::Vote, "Vote");
        offer(can.end_poll, A::EndPoll, Act::EndPoll, "End poll");
        actions
    }

    /// The action a key's `act` stands for on the selected message, if
    /// any. Copying code copies the whole message where there is none.
    pub(super) fn message_action_for(&self, act: Act) -> Option<BarAction> {
        let item = self.selected_item()?;
        let actions = self.message_actions(item);
        let find = |act: Act| {
            actions
                .iter()
                .find(|action| action.act == act)
                .map(|action| action.action.clone())
        };
        find(act).or_else(|| {
            if act == Act::CopyCode {
                find(Act::Copy)
            } else {
                None
            }
        })
    }

    /// Why a key does nothing on the selected message, where that is
    /// worth saying.
    pub(super) fn unavailable_notice(act: Act) -> Option<&'static str> {
        match act {
            Act::Forward => Some("Only messages and files can be forwarded."),
            Act::Open => Some("Nothing to open in this message."),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Poll;

    fn item(kind: ItemKind, body: &str) -> Item {
        Item {
            key: "$1".into(),
            event_id: "$1".into(),
            body: body.into(),
            kind,
            can_pin: true,
            ..Item::default()
        }
    }

    fn keys(app: &App, item: &Item) -> String {
        app.message_actions(item)
            .iter()
            .filter_map(|a| a.key.clone())
            .collect()
    }

    #[test]
    fn each_kind_of_message_offers_what_works_on_it() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        assert_eq!(keys(&app, &item(ItemKind::Text, "hi")), "racvpftm");
        let mut own = item(ItemKind::Text, "see https://x.example\n```\ncode\n```");
        own.can_edit = true;
        own.can_delete = true;
        assert_eq!(keys(&app, &own), "raedocvypftm");
        assert_eq!(keys(&app, &item(ItemKind::Media, "a.png")), "raocpftm");
        // A reminder needs a message the server knows: not one on its
        // way, nor one that was not sent.
        let mut pending = item(ItemKind::Text, "hi");
        pending.pending = true;
        assert_eq!(keys(&app, &pending), "racvpft");
        let mut failed = item(ItemKind::Text, "hi");
        failed.failed = true;
        assert!(!keys(&app, &failed).contains('m'));
        let mut local = item(ItemKind::Text, "hi");
        local.event_id = String::new();
        assert!(!keys(&app, &local).contains('m'));
        assert_eq!(keys(&app, &item(ItemKind::Redacted, "")), "");
        // Polls cannot be forwarded, so it is not offered.
        let poll = item(ItemKind::Poll(Poll::default()), "Lunch?");
        assert!(!keys(&app, &poll).contains('f'));
        // Pinning only where one's level lets one change the pinned
        // messages.
        let mut unpinnable = item(ItemKind::Text, "hi");
        unpinnable.can_pin = false;
        assert_eq!(keys(&app, &unpinnable), "racvftm");
        // Inside a thread there is no thread to open.
        app.state.open_thread = Some("$root".into());
        assert!(!keys(&app, &item(ItemKind::Text, "hi")).contains('t'));
        assert_eq!(keys(&app, &own), "raedocvypfm");
        // The pinned messages are for reading: no answer, no edit.
        app.state.open_thread = Some(crate::matrix::PINNED_VIEW.into());
        assert_eq!(keys(&app, &own), "adocvypfm");
    }
}
