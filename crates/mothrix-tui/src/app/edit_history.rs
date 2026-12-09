// SPDX-License-Identifier: MPL-2.0

//! The versions of an edited message (`h` on it): as it was sent, then
//! each edit, oldest first, loaded from the server when asked.

use crossterm::event::{KeyCode, KeyEvent};

use super::App;
use crate::{matrix::Command, model::Version};

#[derive(Clone, Debug)]
pub struct EditHistory {
    pub event_id: String,
    /// `None` until the backend answered; empty when it could not load them.
    pub versions: Option<Vec<Version>>,
    /// The first line shown.
    pub scroll: usize,
}

impl App {
    /// Ask for the versions of the message `event_id` in the open room.
    pub(super) fn open_edit_history(&mut self, event_id: String, commands: &mut Vec<Command>) {
        let Some(room_id) = self.state.open_room.clone() else {
            return;
        };
        commands.push(Command::EditHistory {
            room_id,
            event_id: event_id.clone(),
        });
        self.overlays.open(EditHistory {
            event_id,
            versions: None,
            scroll: 0,
        });
    }

    pub(super) fn on_edit_history(&mut self, event_id: &str, versions: Vec<Version>) {
        if let Some(dialog) = self.overlays.get_mut::<EditHistory>()
            && dialog.event_id == event_id
        {
            dialog.versions = Some(versions);
        }
    }

    pub(super) fn on_edit_history_key(&mut self, key: KeyEvent) {
        let Some(dialog) = self.overlays.get_mut::<EditHistory>() else {
            return;
        };
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'h') | KeyCode::Enter => {
                self.overlays.close::<EditHistory>()
            }
            KeyCode::Up | KeyCode::Char('k') => dialog.scroll = dialog.scroll.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => dialog.scroll += 1,
            KeyCode::PageUp => dialog.scroll = dialog.scroll.saturating_sub(10),
            KeyCode::PageDown => dialog.scroll += 10,
            KeyCode::Home => dialog.scroll = 0,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::accounts::Frontend as _;
    use crossterm::event::{Event, KeyModifiers};

    use super::*;
    use crate::{
        matrix::Update,
        model::{Item, ItemKind},
        theme,
    };

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    #[test]
    fn h_on_an_edited_message_asks_for_its_versions() {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.state.open_room = Some("!a".into());
        let item = |id: &str, edited: bool| Item {
            key: id.into(),
            event_id: id.into(),
            kind: ItemKind::Text,
            body: "hi".into(),
            edited,
            ..Item::default()
        };
        app.tell(Update::Timeline {
            room_id: "!a".into(),
            items: vec![item("$1", false), item("$2", true)],
        });
        // Not edited: no history.
        app.selected = Some("$1".into());
        app.focus = crate::app::Focus::Timeline;
        assert!(app.on_event(key(KeyCode::Char('h'))).is_empty());
        app.selected = Some("$2".into());
        let commands = app.on_event(key(KeyCode::Char('h')));
        assert!(
            matches!(&commands[..], [Command::EditHistory { room_id, event_id }]
                if room_id == "!a" && event_id == "$2"),
            "{commands:?}"
        );
        app.tell(Update::EditHistory {
            room_id: "!a".into(),
            event_id: "$2".into(),
            versions: vec![Version {
                ts_ms: 1,
                body: "hello".into(),
            }],
        });
        let dialog = app.overlays.get::<EditHistory>().unwrap();
        assert_eq!(dialog.versions.as_ref().unwrap()[0].body, "hello");
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<EditHistory>());
    }
}
