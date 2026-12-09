// SPDX-License-Identifier: MPL-2.0

//! The room info beside the conversation (`Alt+I`): the open room's info
//! and people, and its settings as a second page, with the keys and
//! clicks of the dialogs they otherwise are. It follows the room that is
//! open. Also the widths of the room list and of this panel: each border
//! is dragged with the mouse or moved with `Alt+Shift+←/→`, and kept in
//! the preferences.

use mothrix_core::prefs::Prefs;

use super::{App, Focus, RoomInfo, RoomSettingsDialog};
use crate::{app::InfoMode, matrix::Command};

/// The narrowest and widest room list, and panel (the settings' rows
/// offer the same).
pub use mothrix_core::pref_rows::{LIST_WIDTHS, PANEL_WIDTHS};
/// What the conversation keeps beside the room list, at least.
const CONVERSATION_BESIDE_LIST: u16 = 36;
/// What it keeps beside the panel too: less, and the panel is not shown.
const CONVERSATION_BESIDE_PANEL: u16 = 40;
/// Below this the room list is not shown at all.
const LIST_FROM: u16 = 60;
/// How far `Alt+Shift+←/→` moves a border.
const STEP: u16 = 2;

/// The columns of the screen: the room list's and the panel's (0 where
/// either is not shown); the conversation has the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    pub list: u16,
    pub panel: u16,
}

/// What a terminal `width` columns wide shows of the room list and the
/// panel, by the preferences.
pub fn columns(width: u16, prefs: &Prefs) -> Columns {
    let list = if width < LIST_FROM {
        0
    } else {
        prefs
            .room_list_width
            .clamp(LIST_WIDTHS.0, LIST_WIDTHS.1)
            .min(width - CONVERSATION_BESIDE_LIST)
    };
    let room = width.saturating_sub(list + CONVERSATION_BESIDE_PANEL);
    let panel = prefs
        .info_panel_width
        .clamp(PANEL_WIDTHS.0, PANEL_WIDTHS.1)
        .min(room);
    Columns {
        list,
        panel: if prefs.info_panel && panel >= PANEL_WIDTHS.0 {
            panel
        } else {
            0
        },
    }
}

/// The room info beside the conversation: the info, and the settings
/// while they are open over it.
#[derive(Clone, Debug)]
pub struct InfoPanel {
    pub info: RoomInfo,
    pub settings: Option<RoomSettingsDialog>,
}

/// A border that can be moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Border {
    /// Between the room list and the conversation.
    List,
    /// Between the conversation and the panel.
    Panel,
}

impl App {
    /// Whether the panel fits on the screen as it was last drawn.
    pub(crate) fn panel_fits(&self) -> bool {
        let open = Prefs {
            info_panel: true,
            ..self.state.prefs.clone()
        };
        columns(self.screen_width, &open).panel > 0
    }

    /// Whether the panel is on the screen.
    pub(crate) fn panel_shown(&self) -> bool {
        self.panel.is_some() && columns(self.screen_width, &self.state.prefs).panel > 0
    }

    /// `Alt+I`, a click on the room's name: the panel opens, or closes.
    /// Where it does not fit, the room info opens as a dialog.
    pub(crate) fn toggle_info_panel(&mut self, commands: &mut Vec<Command>) {
        if self.panel_shown() {
            return self.close_info_panel();
        }
        let Some(room_id) = self.state.open_room.clone() else {
            self.notice = Some("Open a room first.".to_owned());
            return;
        };
        if !self.panel_fits() {
            return self.open_room_info(room_id, commands);
        }
        self.open_info_panel();
    }

    fn open_info_panel(&mut self) {
        if !self.state.prefs.info_panel {
            let before = self.state.prefs.clone();
            self.state.prefs.info_panel = true;
            self.state.prefs_changed(&before);
        }
        self.follow_panel();
        if self.panel.is_some() {
            self.focus = Focus::Panel;
        }
    }

    fn close_info_panel(&mut self) {
        let before = self.state.prefs.clone();
        self.state.prefs.info_panel = false;
        self.state.prefs_changed(&before);
        self.panel = None;
        if self.focus == Focus::Panel {
            self.focus = Focus::Composer;
        }
    }

    /// The room info of `room_id`, asked for (`/info`, `i` in the room
    /// list, the room menu): in the panel where it is the open room and
    /// the panel fits, else as a dialog.
    pub(crate) fn show_room_info(&mut self, room_id: String, commands: &mut Vec<Command>) {
        if self.state.open_room.as_deref() == Some(room_id.as_str()) && self.panel_fits() {
            self.open_info_panel();
            if let Some(panel) = &mut self.panel {
                panel.settings = None;
                panel.info.mode = InfoMode::List;
            }
        } else {
            self.open_room_info(room_id, commands);
        }
    }

    /// The panel shows the room that is open: called after every event
    /// and update. A room it did not show yet is asked about.
    pub(crate) fn follow_panel(&mut self) {
        let room = self
            .state
            .open_room
            .clone()
            .filter(|_| self.state.prefs.info_panel);
        let Some(room_id) = room else {
            self.panel = None;
            if self.focus == Focus::Panel {
                self.focus = Focus::Composer;
            }
            return;
        };
        if self.panel.as_ref().map(|panel| &panel.info.room_id) == Some(&room_id) {
            return;
        }
        self.panel = Some(InfoPanel {
            info: RoomInfo {
                room_id: room_id.clone(),
                details: None,
                cursor: 0,
                mode: InfoMode::List,
            },
            settings: None,
        });
        self.send_later(Command::RoomDetails { room_id });
    }

    /// Keys while the panel has them: those of the page it shows.
    pub(super) fn on_panel_key(
        &mut self,
        key: crossterm::event::KeyEvent,
        commands: &mut Vec<Command>,
    ) {
        match &self.panel {
            Some(panel) if panel.settings.is_some() => self.on_room_settings_key(key, commands),
            Some(_) => self.on_room_info_key(key, commands),
            None => self.focus = Focus::Composer,
        }
    }

    /// `Alt+Shift+←/→`: the border of the part that has the keys moves
    /// that way, the room list's unless the panel has them.
    pub(super) fn move_border(&mut self, right: bool) {
        let shown = columns(self.screen_width, &self.state.prefs);
        let border = if self.focus == Focus::Panel && shown.panel > 0 {
            Border::Panel
        } else {
            Border::List
        };
        let at = match border {
            Border::List => shown.list,
            Border::Panel => self.screen_width - shown.panel,
        };
        let to = if right {
            at.saturating_add(STEP)
        } else {
            at.saturating_sub(STEP)
        };
        self.border_to(border, to);
    }

    /// Put `border` at the column `x` (the panel's: where it begins), as
    /// far as its part may be that wide on this screen.
    pub(crate) fn border_to(&mut self, border: Border, x: u16) {
        if self.screen_width == 0 {
            return;
        }
        let mut prefs = self.state.prefs.clone();
        let shown = columns(self.screen_width, &prefs);
        match border {
            Border::List if shown.list == 0 => return,
            Border::List => {
                prefs.room_list_width = x.clamp(LIST_WIDTHS.0, LIST_WIDTHS.1);
                prefs.room_list_width = columns(self.screen_width, &prefs).list;
            }
            Border::Panel if shown.panel == 0 => return,
            Border::Panel => {
                prefs.info_panel_width = self
                    .screen_width
                    .saturating_sub(x)
                    .clamp(PANEL_WIDTHS.0, PANEL_WIDTHS.1);
                prefs.info_panel_width = columns(self.screen_width, &prefs).panel;
            }
        }
        if prefs != self.state.prefs {
            let before = std::mem::replace(&mut self.state.prefs, prefs);
            self.state.prefs_changed(&before);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::accounts::Frontend as _;
    use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};

    use super::*;
    use crate::{app::Effect, matrix::Update, model::RoomEntry, theme};

    fn prefs(list: u16, panel: Option<u16>) -> Prefs {
        Prefs {
            room_list_width: list,
            info_panel: panel.is_some(),
            info_panel_width: panel.unwrap_or(44),
            ..Prefs::default()
        }
    }

    #[test]
    fn the_conversation_keeps_its_room_and_the_panel_goes_first() {
        // As before the widths could be chosen: 32, 24 on 60 columns,
        // none below.
        assert_eq!(columns(120, &prefs(32, None)).list, 32);
        assert_eq!(columns(60, &prefs(32, None)).list, 24);
        assert_eq!(columns(59, &prefs(32, None)).list, 0);
        assert_eq!(columns(200, &prefs(90, None)).list, 60);
        assert_eq!(columns(200, &prefs(3, None)).list, 16);
        // The panel takes what the conversation can spare, or nothing.
        assert_eq!(
            columns(160, &prefs(32, Some(44))),
            Columns {
                list: 32,
                panel: 44
            }
        );
        assert_eq!(columns(110, &prefs(32, Some(44))).panel, 38);
        assert_eq!(columns(101, &prefs(32, Some(44))).panel, 0);
        assert_eq!(columns(300, &prefs(32, Some(200))).panel, 80);
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn app_in_room(width: u16) -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.screen_width = width;
        app.tell(Update::Rooms(
            ["!a", "!b"]
                .map(|id| RoomEntry {
                    id: id.into(),
                    name: id.into(),
                    ..RoomEntry::default()
                })
                .to_vec(),
        ));
        app.state.open_room = Some("!a".into());
        app.take_effects();
        app
    }

    fn asked(app: &mut App) -> Vec<String> {
        app.take_effects()
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Command(Command::RoomDetails { room_id }) => Some(room_id),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn alt_i_opens_the_panel_beside_the_room_and_it_follows_the_room() {
        let mut app = app_in_room(160);
        app.on_event(key(KeyCode::Char('i'), KeyModifiers::ALT));
        assert!(app.state.prefs.info_panel && app.state.config_dirty);
        assert_eq!(app.focus, Focus::Panel);
        assert_eq!(asked(&mut app), ["!a"]);
        // Its keys are the room info's: Esc gives them back, the panel stays.
        app.on_event(key(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Composer);
        assert!(app.panel_shown());
        // Another room opens: the panel shows that one.
        app.state.open_room = Some("!b".into());
        app.on_event(key(KeyCode::Null, KeyModifiers::NONE));
        assert_eq!(app.panel.as_ref().unwrap().info.room_id, "!b");
        assert_eq!(asked(&mut app), ["!b"]);
        // Tab goes round through it.
        app.focus = Focus::Composer;
        app.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Panel);
        app.on_event(key(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.focus, Focus::Sidebar);
        // Alt+I again closes it, and it stays closed.
        app.on_event(key(KeyCode::Char('i'), KeyModifiers::ALT));
        assert!(app.panel.is_none() && !app.state.prefs.info_panel);
    }

    #[test]
    fn where_the_panel_does_not_fit_the_info_is_a_dialog() {
        let mut app = app_in_room(90);
        app.on_event(key(KeyCode::Char('i'), KeyModifiers::ALT));
        assert!(app.overlays.is_open::<RoomInfo>());
        assert!(!app.state.prefs.info_panel && app.panel.is_none());
    }

    #[test]
    fn info_asked_for_the_open_room_goes_into_the_panel_and_its_settings_too() {
        let mut app = app_in_room(160);
        let mut commands = Vec::new();
        app.show_room_info("!a".into(), &mut commands);
        assert!(!app.overlays.is_open::<RoomInfo>() && app.panel_shown());
        app.on_room_details(crate::model::RoomDetails {
            room_id: "!a".into(),
            name: "A".into(),
            ..Default::default()
        });
        assert!(app.panel.as_ref().unwrap().info.details.is_some());
        // `s`: the settings are the panel's second page; Esc goes back.
        app.on_event(key(KeyCode::Char('s'), KeyModifiers::NONE));
        assert!(app.panel.as_ref().unwrap().settings.is_some());
        assert!(!app.overlays.is_open::<RoomSettingsDialog>());
        app.on_event(key(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.panel.as_ref().unwrap().settings.is_none());
        assert_eq!(app.focus, Focus::Panel);
        // Another room's info is still a dialog.
        app.show_room_info("!b".into(), &mut commands);
        assert!(app.overlays.is_open::<RoomInfo>());
    }

    #[test]
    fn a_border_moves_by_keys_and_by_dragging_as_far_as_it_may() {
        let mut app = app_in_room(160);
        let alt_shift = KeyModifiers::ALT | KeyModifiers::SHIFT;
        app.on_event(key(KeyCode::Right, alt_shift));
        assert_eq!(app.state.prefs.room_list_width, 34);
        assert!(app.state.config_dirty);
        app.border_to(Border::List, 5);
        assert_eq!(app.state.prefs.room_list_width, 16);
        app.border_to(Border::List, 150);
        assert_eq!(app.state.prefs.room_list_width, 60);
        // The panel's, while it has the keys: ← makes it wider.
        app.on_event(key(KeyCode::Char('i'), KeyModifiers::ALT));
        app.state.prefs.room_list_width = 32;
        app.on_event(key(KeyCode::Left, alt_shift));
        assert_eq!(app.state.prefs.info_panel_width, 46);
        // As wide as it may be: here what the conversation spares.
        app.screen_width = 140;
        app.border_to(Border::Panel, 10);
        assert_eq!(app.state.prefs.info_panel_width, 140 - 32 - 40);
        app.screen_width = 200;
        app.border_to(Border::Panel, 10);
        assert_eq!(app.state.prefs.info_panel_width, 80);
    }
}
