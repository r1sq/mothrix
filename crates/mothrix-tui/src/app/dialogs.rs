// SPDX-License-Identifier: MPL-2.0

//! The search dialog, own sections, the room menu, and the marks and
//! corrections of the message box (checked by `checking`).

use super::*;
use crate::{
    checking,
    model::{GrammarMatch, SearchHit},
};

/// The menu a right-click on a room opens.
#[derive(Clone, Debug, Default)]
pub struct RoomMenu {
    pub room: RoomKey,
    /// Where the click was.
    pub x: u16,
    pub y: u16,
    pub cursor: usize,
}

/// An entry of a room's right-click menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoomMenuItem {
    Open,
    Pin,
    Section,
    Priority,
    Notify,
    Info,
    Leave,
}

/// A row of the section picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionRow {
    /// Into this section.
    Section(String),
    /// Into a new one, named next.
    New,
    /// Out of the user's sections.
    Out,
    /// To the dialog for renaming and reordering them.
    Manage,
}

/// The dialog for renaming, reordering and removing the user's sections.
#[derive(Clone, Debug, Default)]
pub struct SectionManager {
    pub cursor: usize,
    /// The new name being typed for the section under the cursor.
    pub renaming: Option<Input>,
    /// The name of the section that is being renamed: another device
    /// can take away or move sections under the open field, and the
    /// row it stood in is then another section's.
    pub renamed: String,
    /// The section whose removal was asked about (by its name: rows move
    /// under the question too); the same key or click again, or `y`,
    /// removes it, anything else takes the question back.
    pub removing: Option<String>,
}

/// A change made in the section manager, to the section at this position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionEdit {
    Select(usize),
    Up(usize),
    Down(usize),
    Rename(usize),
    Delete(usize),
    /// Listed in the unread view too, or no longer.
    Unread(usize),
}

/// The dialog for putting a room into one of the user's own sections.
#[derive(Clone, Debug, Default)]
pub struct SectionPicker {
    pub room: RoomKey,
    /// The row the cursor was put on; where it is now is
    /// [`App::section_picker_cursor`].
    pub cursor: usize,
    /// What the cursor was put on: sections another device adds or
    /// removes meanwhile move it to another row, and it follows.
    pub on: Option<SectionRow>,
    /// The name of a new section being typed.
    pub naming: Option<Input>,
}

/// The corrections offered for the marked text under the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpellPopup {
    start: usize,
    end: usize,
    suggestions: Vec<String>,
    /// What LanguageTool says is wrong (none for the built-in check).
    message: Option<String>,
    /// A word that can be added to the ignore list.
    ignorable: bool,
    /// The arrow keys chose a correction, so Enter applies it.
    engaged: bool,
}

/// The search dialog.
#[derive(Clone, Debug, Default)]
pub struct Search {
    pub input: Input,
    /// Search every chat instead of only the open one.
    pub all_chats: bool,
    pub hits: Vec<SearchHit>,
    pub selected: usize,
    /// The (query, scope) the current `hits` belong to.
    pub searched: Option<(String, bool)>,
    pub waiting: bool,
}

impl App {
    // -- own sections ---------------------------------------------------------

    /// Rows of the section picker: (label, the room is in it).
    pub fn section_picker_rows(&self) -> Vec<(String, bool)> {
        let Some(picker) = self.overlays.get::<SectionPicker>() else {
            return Vec::new();
        };
        let mut rows: Vec<(String, bool)> = self
            .state
            .sections
            .iter()
            .map(|section| (section.name.clone(), section.rooms.contains(&picker.room)))
            .collect();
        let in_one = rows.iter().any(|(_, current)| *current);
        rows.push(("New section…".to_owned(), false));
        if in_one {
            rows.push(("No section".to_owned(), false));
        }
        if !self.state.sections.is_empty() {
            rows.push(("Rename or reorder sections…".to_owned(), false));
        }
        rows
    }

    /// Ask which section the room under the sidebar cursor should go in.
    pub(super) fn open_section_picker(&mut self) {
        let Some(key) = self.room_under_cursor() else {
            return;
        };
        self.overlays.open(SectionPicker {
            room: key,
            ..SectionPicker::default()
        });
        self.put_section_picker_cursor(0);
    }

    /// Put a room into the section `name` (made if new), or into none.
    /// Returns whether it went; if not, the notice says why.
    pub fn assign_section(&mut self, key: &RoomKey, name: Option<&str>) -> bool {
        match self.state.put_into_section(key, name) {
            Ok(notice) => {
                // Own sections live in the mixed list: it is on now.
                if let Some(notice) = notice {
                    self.sidebar_scroll = 0;
                    self.notice = Some(notice.to_owned());
                }
                true
            }
            Err(reason) => {
                self.notice = Some(reason);
                false
            }
        }
    }

    // -- the right-click menu of a room ---------------------------------------

    pub fn room_menu_rows(&self) -> Vec<(RoomMenuItem, String)> {
        let room = self
            .overlays
            .get::<RoomMenu>()
            .and_then(|menu| self.state.rooms.iter().find(|room| room.id == menu.room));
        let Some(room) = room else {
            return Vec::new();
        };
        let pin = if room.favourite {
            "Unpin"
        } else {
            "Pin to top"
        };
        let priority = if room.low_priority {
            "Normal priority"
        } else {
            "Low priority"
        };
        let mut rows = vec![
            (RoomMenuItem::Open, "Open".to_owned()),
            (RoomMenuItem::Pin, pin.to_owned()),
            (RoomMenuItem::Section, "Move to section…".to_owned()),
            (RoomMenuItem::Priority, priority.to_owned()),
        ];
        // Choosing it goes on to the next setting. Not in IServ mode.
        if self.state.room_features(&room.id).room_notify {
            rows.push((
                RoomMenuItem::Notify,
                format!("Notify: {}", room.notify.label()),
            ));
        }
        rows.extend([
            (RoomMenuItem::Info, "Room info…".to_owned()),
            (RoomMenuItem::Leave, "Leave…".to_owned()),
        ]);
        rows
    }

    pub(super) fn pick_room_menu(&mut self, item: RoomMenuItem, commands: &mut Vec<Command>) {
        let Some(menu) = self.overlays.take::<RoomMenu>() else {
            return;
        };
        match item {
            RoomMenuItem::Open => self.open(menu.room, commands),
            RoomMenuItem::Pin => self.toggle_pin(&menu.room, commands),
            RoomMenuItem::Section => {
                self.cursor = Cursor::Room(menu.room);
                self.open_section_picker();
            }
            RoomMenuItem::Priority => self.toggle_low_priority(&menu.room, commands),
            RoomMenuItem::Notify => {
                if let Some(room) = self
                    .state
                    .rooms
                    .iter_mut()
                    .find(|room| room.id == menu.room)
                {
                    // Shown at once; the server's word follows.
                    room.notify = room.notify.next();
                    commands.push(Command::SetNotify {
                        room: menu.room.clone(),
                        mode: room.notify,
                    });
                    self.notice = Some(format!("Notifications: {}.", room.notify.label()));
                }
                // Stays open, to go on to the next choice.
                self.overlays.open(menu);
            }
            RoomMenuItem::Info => self.show_room_info(menu.room, commands),
            RoomMenuItem::Leave => {
                self.open_room_info(menu.room, commands);
                if let Some(info) = self.overlays.get_mut::<RoomInfo>() {
                    info.mode =
                        super::roominfo::InfoMode::Confirm(super::roominfo::InfoConfirm::Leave);
                }
            }
        }
    }

    pub(super) fn on_room_menu_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        let items: Vec<RoomMenuItem> = self
            .room_menu_rows()
            .into_iter()
            .map(|(item, _)| item)
            .collect();
        let rows = items.len().max(1);
        let Some(menu) = self.overlays.get_mut::<RoomMenu>() else {
            return;
        };
        match crate::keys::as_arrow(key).code {
            KeyCode::Up => {
                menu.cursor = menu.cursor.checked_sub(1).unwrap_or(rows - 1);
            }
            KeyCode::Down | KeyCode::Tab => {
                menu.cursor = (menu.cursor + 1) % rows;
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(item) = items.get(menu.cursor).copied() {
                    self.pick_room_menu(item, commands);
                }
            }
            _ => self.overlays.close::<RoomMenu>(),
        }
    }

    /// What row `index` of the section picker does.
    pub fn section_picker_row(&self, index: usize) -> Option<SectionRow> {
        let rows = self.section_picker_rows().len();
        let count = self.state.sections.len();
        Some(if index < count {
            SectionRow::Section(self.state.sections[index].name.clone())
        } else if index == count {
            SectionRow::New
        } else if count > 0 && index + 1 == rows {
            SectionRow::Manage
        } else if index < rows {
            SectionRow::Out
        } else {
            return None;
        })
    }

    pub(super) fn pick_section(&mut self, row: SectionRow) {
        let new_row = self.state.sections.len();
        let Some(picker) = self.overlays.get_mut::<SectionPicker>() else {
            return;
        };
        let room = picker.room.clone();
        match row {
            SectionRow::Section(name) => {
                self.assign_section(&room, Some(&name));
                self.overlays.close::<SectionPicker>();
            }
            SectionRow::New => {
                picker.naming = Some(Input::default());
                self.put_section_picker_cursor(new_row);
            }
            SectionRow::Manage => self.open_section_manager(0),
            SectionRow::Out => {
                self.assign_section(&room, None);
                self.overlays.close::<SectionPicker>();
            }
        }
    }

    // -- renaming and reordering sections -------------------------------------

    pub(crate) fn open_section_manager(&mut self, at: usize) {
        if self.state.sections.is_empty() {
            self.notice = Some(match self.keymap.short(crate::keys::Act::ToSection) {
                Some(key) => format!("No sections yet: press {key} on a room to make one."),
                None => "No sections yet: put a room into one from its menu.".to_owned(),
            });
            return;
        }
        self.overlays.close::<SectionPicker>();
        self.overlays.open(SectionManager {
            cursor: at.min(self.state.sections.len() - 1),
            renaming: None,
            renamed: String::new(),
            removing: None,
        });
    }

    pub(crate) fn edit_section(&mut self, edit: SectionEdit) {
        if !self.overlays.is_open::<SectionManager>() {
            return;
        }
        let (SectionEdit::Select(index)
        | SectionEdit::Up(index)
        | SectionEdit::Down(index)
        | SectionEdit::Rename(index)
        | SectionEdit::Delete(index)
        | SectionEdit::Unread(index)) = edit;
        let Some(name) = self
            .state
            .sections
            .get(index)
            .map(|section| section.name.clone())
        else {
            return;
        };
        let mut renaming = None;
        // Asked about before this click or key: only a second "delete"
        // of the same section is the answer, anything else takes the
        // question back.
        let asked = self
            .overlays
            .get_mut::<SectionManager>()
            .and_then(|manager| manager.removing.take());
        let mut removing = None;
        match edit {
            SectionEdit::Select(_) => {}
            SectionEdit::Up(_) | SectionEdit::Down(_) => {
                let down = matches!(edit, SectionEdit::Down(_));
                if self.state.sections.move_section(&name, down) {
                    self.state.config_dirty = true;
                }
            }
            SectionEdit::Rename(_) => {
                let mut input = Input::default();
                input.set(&name);
                renaming = Some(input);
            }
            // Its chats, and those of its subsections, go back to the
            // general list, on the account's other devices too: asked
            // first (unless nothing would go with it).
            SectionEdit::Delete(_) => {
                if asked.as_deref() == Some(name.as_str()) || self.removal_question(&name).is_none()
                {
                    self.state.remove_section(&name);
                } else {
                    removing = Some(name.clone());
                }
            }
            SectionEdit::Unread(_) => {
                // One section, by core's rule, as the app's screens do; a
                // subsection listed with its parent has nothing to change.
                let unread = self.state.sections.rows(&self.state.prefs)[index].unread;
                match unread {
                    crate::sections::Unread::Inherited => {
                        self.notice = Some(
                            "It is in the unread view with its parent: change it there.".to_owned(),
                        );
                    }
                    crate::sections::Unread::Picked | crate::sections::Unread::No => {
                        let keep = unread == crate::sections::Unread::No;
                        self.state.keep_section_unread(&name, keep);
                        self.keep_cursor_listed();
                    }
                }
            }
        }
        if self.state.sections.is_empty() {
            self.overlays.close::<SectionManager>();
            return;
        }
        // The cursor stays on the section that was acted on.
        let cursor = self
            .state
            .sections
            .iter()
            .position(|section| section.name == name)
            .unwrap_or(index.min(self.state.sections.len() - 1));
        let renamed = match renaming {
            Some(_) => name,
            None => String::new(),
        };
        self.overlays.open(SectionManager {
            cursor,
            renaming,
            renamed,
            removing,
        });
    }

    /// What is asked before the own section `name` is removed: what goes
    /// with it. Nothing for a section without chats and subsections,
    /// which is removed at once: `OwnSections` keeps none (a section is
    /// there only while it holds something), so that is no more than
    /// what happens where one is met all the same.
    pub fn removal_question(&self, name: &str) -> Option<String> {
        let sub = |other: &str| crate::sections::parent_name(other) == Some(name);
        let (mut subsections, mut chats) = (0, 0);
        for section in self.state.sections.iter() {
            if section.name == name {
                chats += section.rooms.len();
            } else if sub(&section.name) {
                subsections += 1;
                chats += section.rooms.len();
            }
        }
        if subsections == 0 && chats == 0 {
            return None;
        }
        let label = crate::sections::label(name);
        let with = match subsections {
            0 => String::new(),
            1 => " and its subsection".to_owned(),
            n => format!(" and its {n} subsections"),
        };
        let back = match chats {
            0 => String::new(),
            1 => " Its chat goes back to the general list.".to_owned(),
            n => format!(" Their {n} chats go back to the general list."),
        };
        Some(format!("Remove \"{label}\"{with}?{back}"))
    }

    /// Give the section at `index` a new name; "Parent/Name" makes it a
    /// subsection (or moves it to another parent).
    fn rename_section(&mut self, index: usize, typed: &str) -> Result<String, String> {
        let old = self.state.sections[index].name.clone();
        self.state.rename_section(&old, typed)
    }

    pub(super) fn on_manager_key(&mut self, key: KeyEvent) {
        let count = self.state.sections.len();
        // Another device can take sections away while this is open.
        if count == 0 {
            self.overlays.close::<SectionManager>();
            return;
        }
        let Some(manager) = self.overlays.get_mut::<SectionManager>() else {
            return;
        };
        manager.cursor = manager.cursor.min(count - 1);
        // The field stays with its section, wherever that is by now.
        if manager.renaming.is_some() {
            let renamed = &manager.renamed;
            match self
                .state
                .sections
                .iter()
                .position(|section| section.name == *renamed)
            {
                Some(at) => manager.cursor = at,
                None => {
                    manager.renaming = None;
                    self.notice = Some("That section is no longer there.".to_owned());
                    return;
                }
            }
        }
        let cursor = manager.cursor;
        if let Some(input) = manager.renaming.as_mut() {
            match key.code {
                KeyCode::Esc => manager.renaming = None,
                KeyCode::Enter => {
                    let typed = input.text().to_owned();
                    match self.rename_section(cursor, &typed) {
                        Ok(name) => {
                            let cursor = self
                                .state
                                .sections
                                .iter()
                                .position(|section| section.name == name)
                                .unwrap_or(0);
                            self.overlays.open(SectionManager {
                                cursor,
                                renaming: None,
                                renamed: String::new(),
                                removing: None,
                            });
                        }
                        Err(reason) => self.notice = Some(reason),
                    }
                }
                _ => {
                    input.edit(key);
                }
            }
            return;
        }
        // A removal asked about: the same key again or `y` is yes (for
        // the section asked about, wherever it is by now), any other key
        // only takes the question back.
        if let Some(asked) = manager.removing.clone() {
            let yes = matches!(
                key.code,
                KeyCode::Delete | KeyCode::Char('d') | KeyCode::Char('y')
            );
            match self
                .state
                .sections
                .iter()
                .position(|section| section.name == asked)
            {
                Some(at) if yes => self.edit_section(SectionEdit::Delete(at)),
                _ => manager.removing = None,
            }
            return;
        }
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        // The key that opened it closes it again.
        let again = self.keymap.is(crate::keys::Act::Sections, &key);
        match crate::keys::as_arrow(key).code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<SectionManager>(),
            KeyCode::Up if shift => self.edit_section(SectionEdit::Up(cursor)),
            KeyCode::Down if shift => self.edit_section(SectionEdit::Down(cursor)),
            KeyCode::Char('K') => self.edit_section(SectionEdit::Up(cursor)),
            KeyCode::Char('J') => self.edit_section(SectionEdit::Down(cursor)),
            KeyCode::Up => {
                manager.cursor = cursor.checked_sub(1).unwrap_or(count - 1);
            }
            KeyCode::Down | KeyCode::Tab => {
                manager.cursor = (cursor + 1) % count;
            }
            KeyCode::Enter | KeyCode::Char('r') => self.edit_section(SectionEdit::Rename(cursor)),
            KeyCode::Delete | KeyCode::Char('d') => self.edit_section(SectionEdit::Delete(cursor)),
            KeyCode::Char('u') => self.edit_section(SectionEdit::Unread(cursor)),
            _ if again => self.overlays.close::<SectionManager>(),
            _ => {}
        }
    }

    /// The row the section picker's cursor is on: the one it was put on
    /// (`on`), wherever sections another device added or removed moved
    /// it; else where it was, within the rows.
    pub fn section_picker_cursor(&self) -> usize {
        let rows = self.section_picker_rows().len();
        let Some(picker) = self.overlays.get::<SectionPicker>() else {
            return 0;
        };
        picker
            .on
            .as_ref()
            .and_then(|on| {
                (0..rows).find(|&index| self.section_picker_row(index).as_ref() == Some(on))
            })
            .unwrap_or(picker.cursor.min(rows.saturating_sub(1)))
    }

    /// Put the section picker's cursor on row `cursor`, and so on what
    /// is there.
    fn put_section_picker_cursor(&mut self, cursor: usize) {
        let on = self.section_picker_row(cursor);
        if let Some(picker) = self.overlays.get_mut::<SectionPicker>() {
            picker.cursor = cursor;
            picker.on = on;
        }
    }

    pub(super) fn on_section_key(&mut self, key: KeyEvent) {
        let cursor = self.section_picker_cursor();
        let rows = self.section_picker_rows().len();
        let Some(picker) = self.overlays.get_mut::<SectionPicker>() else {
            return;
        };
        if let Some(input) = picker.naming.as_mut() {
            match key.code {
                KeyCode::Esc => picker.naming = None,
                KeyCode::Enter => {
                    let typed = input.text().trim().to_owned();
                    let room = picker.room.clone();
                    if typed.is_empty() {
                        picker.naming = None;
                    } else {
                        // Naming a section that exists puts the room there.
                        if self.assign_section(&room, Some(&typed)) {
                            self.overlays.close::<SectionPicker>();
                        }
                    }
                }
                _ => {
                    input.edit(key);
                }
            }
            return;
        }
        // The key that opened it closes it again.
        let again = self.keymap.is(crate::keys::Act::ToSection, &key);
        match crate::keys::as_arrow(key).code {
            KeyCode::Esc | KeyCode::Char('q') => self.overlays.close::<SectionPicker>(),
            KeyCode::Up => {
                self.put_section_picker_cursor(cursor.checked_sub(1).unwrap_or(rows - 1));
            }
            KeyCode::Down | KeyCode::Tab => {
                self.put_section_picker_cursor((cursor + 1) % rows);
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(row) = self.section_picker_row(cursor) {
                    self.pick_section(row);
                }
            }
            _ if again => self.overlays.close::<SectionPicker>(),
            _ => {}
        }
    }

    // -- search ---------------------------------------------------------------

    /// Open the search dialog, for the open chat if there is one.
    pub(super) fn open_search(&mut self, query: &str) {
        let mut search = Search {
            all_chats: self.state.open_room.is_none(),
            ..Search::default()
        };
        search.input.set(query);
        self.overlays.close::<SettingsDialog>();
        self.overlays.open(search);
    }

    fn run_search(&mut self, commands: &mut Vec<Command>) {
        let open_room = self.state.open_room.clone();
        let Some(search) = self.overlays.get_mut::<Search>() else {
            return;
        };
        let query = search.input.text().trim().to_owned();
        if query.is_empty() {
            return;
        }
        // Without an open chat there is only "everywhere".
        search.all_chats |= open_room.is_none();
        search.searched = Some((query.clone(), search.all_chats));
        search.waiting = true;
        search.hits.clear();
        search.selected = 0;
        let room = if search.all_chats { None } else { open_room };
        commands.push(Command::Search {
            nth: 0,
            query,
            room,
        });
    }

    pub(super) fn open_hit(&mut self, key: RoomKey, event_id: String, commands: &mut Vec<Command>) {
        if self.overlays.take::<Search>().is_none() {
            return;
        }
        self.go_to_message(key, event_id, commands);
    }

    /// Open the room `key` and look for the message `event_id` there: a
    /// search hit, or a poll of the polls dialog.
    pub(super) fn go_to_message(
        &mut self,
        key: RoomKey,
        event_id: String,
        commands: &mut Vec<Command>,
    ) {
        // The open room again: out of its thread, where the message is
        // not. Looked for only where the hit's room opened.
        let left = self.state.conversation();
        let (opening, reveal) = self.state.open_hit(&key, &event_id);
        self.opened(key, left, opening, true, commands);
        let Some(reveal) = reveal else { return };
        self.notice = Some("Loading that message…".to_owned());
        commands.push(reveal);
        self.try_reveal();
    }

    pub(super) fn set_search_scope(&mut self, all_chats: bool) {
        if let Some(search) = self.overlays.get_mut::<Search>() {
            // "This chat" needs a chat.
            search.all_chats = all_chats || self.state.open_room.is_none();
        }
    }

    pub(super) fn on_search_key(&mut self, key: KeyEvent, commands: &mut Vec<Command>) {
        // The key that opened it closes it again.
        let again = self.keymap.is(crate::keys::Act::Search, &key);
        let Some(search) = self.overlays.get_mut::<Search>() else {
            return;
        };
        let count = search.hits.len();
        match key.code {
            KeyCode::Esc => self.overlays.close::<Search>(),
            KeyCode::Tab => {
                let all = !search.all_chats;
                self.set_search_scope(all);
            }
            KeyCode::Up if count > 0 => search.selected = search.selected.saturating_sub(1),
            KeyCode::Down if count > 0 => search.selected = (search.selected + 1).min(count - 1),
            KeyCode::PageUp if count > 0 => search.selected = search.selected.saturating_sub(10),
            KeyCode::PageDown if count > 0 => {
                search.selected = (search.selected + 10).min(count - 1)
            }
            KeyCode::Enter => {
                let current = (search.input.text().trim().to_owned(), search.all_chats);
                // Enter searches; on unchanged results it opens the chosen one.
                if search.searched.as_ref() == Some(&current) && !search.waiting && count > 0 {
                    if let Some(hit) = search.hits.get(search.selected) {
                        let (room, event_id) = (hit.room.clone(), hit.event_id.clone());
                        self.open_hit(room, event_id, commands);
                    }
                } else {
                    self.run_search(commands);
                }
            }
            _ if again => self.overlays.close::<Search>(),
            _ => {
                search.input.edit(key);
            }
        }
    }

    /// What was found for `query`, in all chats or in one room: only the
    /// answer to the search shown (a late one of the other place for the
    /// same words is not).
    pub(super) fn on_search_results(
        &mut self,
        query: String,
        all_chats: bool,
        hits: Vec<SearchHit>,
    ) {
        if let Some(search) = self.overlays.get_mut::<Search>()
            && search.searched == Some((query, all_chats))
        {
            search.hits = hits;
            search.selected = 0;
            search.waiting = false;
        }
    }

    /// Select the message a search result pointed at, once it is loaded.
    /// Go to the message `event_id` that a reply quotes: selected and in
    /// view at once where it is loaded, else once the backend has paged
    /// back to it ([`Command::Reveal`]).
    pub(super) fn go_to_quoted(&mut self, event_id: String, commands: &mut Vec<Command>) {
        if event_id.is_empty() || self.state.open_room.is_none() {
            return;
        }
        let reveal = self.state.jump_to(&event_id);
        self.try_reveal();
        if self.state.jump().is_some() {
            self.notice = Some("Loading that message…".to_owned());
            commands.push(reveal);
        }
    }

    pub(super) fn try_reveal(&mut self) {
        // The jump is core's (`ClientState::jump`): the last one asked
        // in the conversation shown.
        let Some(event_id) = self.state.jump().map(str::to_owned) else {
            return;
        };
        if self
            .state
            .items
            .iter()
            .any(|item| item.event_id == event_id)
        {
            self.state.jumped();
            self.notice = None;
            self.select(event_id);
            self.viewport.reveal_selection();
        }
    }

    // -- checking the message box -------------------------------------------

    /// Hand over dictionaries, as `spelling_loaded` does.
    #[cfg(test)]
    pub fn set_speller(&mut self, speller: std::sync::Arc<dyn crate::spell::Speller>) {
        let asked = self.state.prefs.dictionaries();
        self.spelling_loaded(crate::checking::Loaded {
            languages: asked.clone(),
            asked,
            speller: Some(speller),
            missing: Vec::new(),
            problem: None,
        });
    }

    /// The marked words of the message box, as char ranges.
    pub fn misspelled(&self) -> Vec<(usize, usize)> {
        self.marks_where(true)
    }

    /// Grammar and style problems in the message box, as char ranges.
    pub fn grammar_marks(&self) -> Vec<(usize, usize)> {
        self.marks_where(false)
    }

    fn marks_where(&self, spelling: bool) -> Vec<(usize, usize)> {
        self.checking
            .marks()
            .iter()
            .filter(|mark| mark.spelling == spelling)
            .map(|mark| (mark.start, mark.end))
            .collect()
    }

    /// LanguageTool's answer about `text`.
    pub fn set_grammar(&mut self, text: String, result: Result<Vec<GrammarMatch>, String>) {
        if let Some(said) = self.checking.answered(text, result) {
            self.notice = Some(said);
        }
        self.refresh_spelling();
    }

    /// Typing paused (the main loop's timer, after [`Effect::SpellingPause`]):
    /// the word at the cursor is checked too, and its corrections offered
    /// where it is misspelled; LanguageTool is asked.
    pub fn spelling_paused(&mut self) {
        self.checking.paused();
        self.refresh_spelling();
    }

    /// Mark the message box again if its text, its cursor or what is
    /// known about it changed, and offer the corrections for the marked
    /// text the cursor is on.
    pub(super) fn refresh_spelling(&mut self) {
        self.checking
            .typed(self.composer.text(), Some(self.composer.cursor()));
        let Some(looked) = self.checking.look(&self.state.prefs, &self.state.members) else {
            return;
        };
        if !self.state.prefs.spellcheck {
            self.spell_popup = None;
            return;
        }
        let cursor = self.composer.cursor();
        let on_cursor = |mark: &&checking::Mark| (mark.start..=mark.end).contains(&cursor);
        let marks = self.checking.marks();
        // LanguageTool's word first, then the dictionaries'.
        let mark = marks
            .iter()
            .filter(|mark| mark.message.is_some())
            .find(on_cursor)
            .or_else(|| marks.iter().filter(|mark| mark.spelling).find(on_cursor));
        // The dictionaries' corrections are a search of every dictionary
        // (German: up to a quarter of a second): not at every key that
        // changes a word in the middle of the text, only once typing
        // paused (`spelling_paused` comes here again), or when the
        // cursor is moved onto a word.
        let mark = mark.filter(|mark| {
            mark.message.is_some() || self.checking.is_paused() || looked == checking::Looked::Moved
        });
        self.spell_popup = match mark {
            None => None,
            Some(mark)
                if looked == checking::Looked::Moved
                    && self.spell_popup.as_ref().is_some_and(|popup| {
                        (popup.start, popup.end) == (mark.start, mark.end)
                    }) =>
            {
                self.spell_popup.take()
            }
            Some(mark) => {
                // New marked text: show the popup again even if the last one was closed.
                self.mention_hidden = false;
                Some(SpellPopup {
                    start: mark.start,
                    end: mark.end,
                    suggestions: match mark.message {
                        Some(_) => mark.suggestions.clone(),
                        None => self.checking.suggest(&mark.word),
                    },
                    message: mark.message.clone(),
                    ignorable: mark.spelling,
                    engaged: false,
                })
            }
        };
    }

    /// Whether a correction was chosen with the arrow keys (until then
    /// Enter sends the message).
    pub(super) fn spelling_engaged(&self) -> bool {
        self.spell_popup.as_ref().is_some_and(|popup| popup.engaged)
    }

    pub(super) fn engage_spelling(&mut self) {
        if let Some(popup) = self.spell_popup.as_mut() {
            popup.engaged = true;
        }
    }

    /// Title of the corrections popup: what is wrong, if the server said.
    pub(super) fn spelling_title(&self) -> String {
        match self
            .spell_popup
            .as_ref()
            .and_then(|popup| popup.message.as_deref())
        {
            Some(message) => {
                let short: String = message.chars().take(70).collect();
                let cut = if short.len() < message.len() {
                    "…"
                } else {
                    ""
                };
                format!(" {short}{cut} ")
            }
            None => " spelling · ↓ Enter, or Tab ".to_owned(),
        }
    }

    /// Rows of the corrections popup: the corrections, then "ignore".
    pub(super) fn spelling_rows(&self) -> Vec<(String, String)> {
        let Some(popup) = &self.spell_popup else {
            return Vec::new();
        };
        if self.mention_hidden || self.focus != Focus::Composer {
            return Vec::new();
        }
        let mut rows: Vec<(String, String)> = popup
            .suggestions
            .iter()
            .map(|suggestion| (suggestion.clone(), String::new()))
            .collect();
        if popup.ignorable {
            let word: String = self
                .composer
                .text()
                .chars()
                .skip(popup.start)
                .take(popup.end - popup.start)
                .collect();
            rows.push((format!("Ignore “{word}”"), "always".to_owned()));
        } else if rows.is_empty() {
            rows.push(("No suggestion".to_owned(), "Esc closes".to_owned()));
        }
        rows
    }

    pub(super) fn accept_spelling(&mut self, index: usize) {
        let Some(popup) = self.spell_popup.clone() else {
            return;
        };
        match popup.suggestions.get(index) {
            Some(suggestion) => self
                .composer
                .replace_range(popup.start, popup.end, suggestion),
            None if popup.ignorable => {
                let word: String = self
                    .composer
                    .text()
                    .chars()
                    .skip(popup.start)
                    .take(popup.end - popup.start)
                    .collect();
                if let Some(word) = self.checking.ignore(&word) {
                    self.effects.push(Effect::IgnoreWord(word));
                }
            }
            None => self.mention_hidden = true,
        }
        self.mention_selected = 0;
        self.refresh_spelling();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounts::FrontEnd as _;
    use crate::matrix::Update;
    use crate::spell::Words;
    use std::sync::Arc;

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn ctrl(c: char) -> Event {
        Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL))
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.on_event(key(KeyCode::Char(c)));
        }
    }

    fn room(id: &str, name: &str) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: name.into(),
            ..RoomEntry::default()
        }
    }

    /// Room `!a` open with two messages.
    fn chat() -> App {
        let mut app = App::new(theme::THEMES[0], "@me:x".into());
        app.tell(Update::Rooms(vec![
            room("!a", "Lunch Club"),
            room("!b", "Dev Chat"),
        ]));
        app.on_event(key(KeyCode::Enter));
        let message = |id: &str, body: &str| Item {
            key: id.into(),
            event_id: id.into(),
            body: body.into(),
            ..Item::default()
        };
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![message("$1", "first"), message("$2", "second")],
        });
        app
    }

    fn hit(room: &str, event_id: &str, text: &str) -> SearchHit {
        SearchHit {
            room: room.into(),
            room_name: "Room".into(),
            event_id: event_id.into(),
            sender: "Amy".into(),
            ts_ms: 1,
            text: text.into(),
        }
    }

    #[test]
    fn settings_dialog_changes_and_marks_the_config_for_saving() {
        let mut app = chat();
        app.on_event(key(KeyCode::F(2)));
        assert!(app.overlays.is_open::<SettingsDialog>());
        // Typing does not reach the message box while the dialog is open.
        type_text(&mut app, "x");
        assert!(app.composer.is_empty());

        assert_eq!(app.setting_value(Setting::Theme), "mothrix");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.themes.shown().name, "tokyo-night");
        assert_eq!(app.theme, crate::theme::THEMES[1]);
        app.on_event(key(KeyCode::Left));
        assert_eq!(app.themes.shown().name, "mothrix");
        assert!(app.state.config_dirty);

        // Down to "Notifications" and switch it off.
        for _ in 0..3 {
            app.on_event(key(KeyCode::Down));
        }
        app.on_event(key(KeyCode::Char(' ')));
        assert!(!app.state.prefs.notifications);
        assert_eq!(app.setting_value(Setting::Pref("notifications")), "off");

        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<SettingsDialog>());
    }

    #[test]
    fn picture_setting_cycles_and_follows_what_the_terminal_supports() {
        let mut app = chat();
        app.pictures.kitty_supported = true;
        app.change_setting(Setting::Pref("images"), true);
        assert_eq!(
            (app.state.prefs.images.as_str(), app.pictures.graphics),
            ("kitty", Graphics::Kitty)
        );
        app.change_setting(Setting::Pref("images"), true);
        assert_eq!(
            (app.state.prefs.images.as_str(), app.pictures.graphics),
            ("sixel", Graphics::Sixel)
        );
        app.change_setting(Setting::Pref("images"), true);
        assert_eq!(
            (app.state.prefs.images.as_str(), app.pictures.graphics),
            ("blocks", Graphics::Blocks)
        );
        app.change_setting(Setting::Pref("images"), true);
        assert_eq!(app.pictures.graphics, Graphics::Off);
        app.change_setting(Setting::Pref("images"), true);
        assert_eq!(
            (app.state.prefs.images.as_str(), app.pictures.graphics),
            ("auto", Graphics::Kitty)
        );
    }

    #[test]
    fn a_hit_in_the_open_room_leads_out_of_its_thread() {
        let mut app = chat();
        let mut commands = Vec::new();
        app.enter_thread("$1".into(), &mut commands);
        app.tell(Update::Thread {
            room: "!a".into(),
            root: "$1".into(),
            items: Vec::new(),
        });
        app.overlays.open(Search::default());
        let mut commands = Vec::new();
        app.open_hit("!a".into(), "$2".into(), &mut commands);
        assert!(matches!(
            &commands[..],
            [Command::CloseThread, Command::Reveal { event_id, .. }] if event_id == "$2"
        ));
        assert_eq!(app.state.open_thread, None);
        // The room's conversation comes back, and the message is selected.
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                key: "$2".into(),
                event_id: "$2".into(),
                body: "second".into(),
                ..Item::default()
            }],
        });
        assert_eq!(app.selected.as_deref(), Some("$2"));
        assert_eq!(app.notice, None);
    }

    #[test]
    fn a_thread_that_cannot_be_opened_shows_the_room_again() {
        let mut app = chat();
        let mut commands = Vec::new();
        app.enter_thread("$1".into(), &mut commands);
        app.tell(Update::ThreadFailed {
            room: "!a".into(),
            root: "$1".into(),
        });
        assert_eq!(app.state.open_thread, None);
        app.tell(Update::Timeline {
            room: "!a".into(),
            items: vec![Item::default()],
        });
        assert_eq!(app.state.items.len(), 1);
    }

    #[test]
    fn a_hit_whose_room_is_no_longer_listed_is_not_looked_for_in_the_open_one() {
        let mut app = chat();
        app.overlays.open(Search::default());
        let mut commands = Vec::new();
        app.open_hit("!gone".into(), "$5".into(), &mut commands);
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!a")
        );
        assert_eq!(app.state.jump(), None);
    }

    #[test]
    fn g_goes_to_the_quoted_message_loaded_or_not_yet() {
        let mut app = chat();
        let reply = |id: &str, to: &str| Item {
            key: id.into(),
            event_id: id.into(),
            body: "answer".into(),
            reply: Some(("Amy".into(), "first".into())),
            reply_to: to.into(),
            ..Item::default()
        };
        let mut items = app.state.items.clone();
        items.extend([reply("$3", "$1"), reply("$4", "$0")]);
        app.tell(Update::Timeline {
            room: "!a".into(),
            items,
        });

        // Loaded: selected at once, nothing asked.
        app.select("$3".into());
        let commands = app.on_event(key(KeyCode::Char('g')));
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.selected.as_deref(), Some("$1"));
        // Not loaded: asked for, and selected once it is.
        app.select("$4".into());
        let commands = app.on_event(key(KeyCode::Char('g')));
        assert!(matches!(&commands[..], [Command::Reveal { event_id, .. }] if event_id == "$0"));
        assert_eq!(app.selected.as_deref(), Some("$4"));
        let mut items = app.state.items.clone();
        items.insert(
            0,
            Item {
                key: "$0".into(),
                event_id: "$0".into(),
                body: "older".into(),
                ..Item::default()
            },
        );
        app.tell(Update::Timeline {
            room: "!a".into(),
            items,
        });
        // The second jump asked here (the first found its message).
        app.tell(Update::Reveal {
            nth: 2,
            event_id: "$0".into(),
            found: true,
        });
        assert_eq!(app.selected.as_deref(), Some("$0"));
        // A message that replies to nothing offers nothing to go to.
        let commands = app.on_event(key(KeyCode::Char('g')));
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.selected.as_deref(), Some("$0"));
    }

    #[test]
    fn search_runs_on_enter_and_enter_again_opens_the_result() {
        let mut app = chat();
        app.on_event(ctrl('f'));
        assert!(
            app.overlays
                .get::<Search>()
                .is_some_and(|search| !search.all_chats)
        );
        type_text(&mut app, "pizza");
        assert!(app.composer.is_empty(), "typing goes into the search box");

        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Search { query, room: Some(room), .. }] if query == "pizza" && room == "!a"
        ));
        app.tell(Update::SearchResults {
            nth: 0,
            query: "pizza".into(),
            room: Some("!a".into()),
            hits: vec![hit("!a", "$9", "pizza one"), hit("!a", "$1", "pizza two")],
        });

        app.on_event(key(KeyCode::Down));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Reveal { event_id, .. }] if event_id == "$1"));
        assert!(!app.overlays.is_open::<Search>());
        // "$1" is already loaded, so it is selected right away.
        assert_eq!(app.selected.as_deref(), Some("$1"));
    }

    #[test]
    fn searching_everywhere_opens_the_other_chat_and_waits_for_the_message() {
        let mut app = chat();
        app.on_event(ctrl('f'));
        app.on_event(key(KeyCode::Tab));
        type_text(&mut app, "deploy");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Search { room: None, .. }]
        ));
        app.tell(Update::SearchResults {
            nth: 0,
            query: "deploy".into(),
            room: None,
            hits: vec![hit("!b", "$77", "deploy now")],
        });

        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(
            &commands[..],
            [Command::Open(room), Command::Reveal { event_id, .. }] if room == "!b" && event_id == "$77"
        ));
        assert!(app.selected.is_none());

        // The message arrives later; then it gets selected.
        app.tell(Update::Reveal {
            nth: 1,
            event_id: "$77".into(),
            found: true,
        });
        assert!(app.selected.is_none());
        app.tell(Update::Timeline {
            room: "!b".into(),
            items: vec![Item {
                key: "k".into(),
                event_id: "$77".into(),
                ..Item::default()
            }],
        });
        assert_eq!(app.selected.as_deref(), Some("$77"));
        assert!(app.viewport.wants_reveal());
    }

    #[test]
    fn results_for_an_outdated_query_are_dropped() {
        let mut app = chat();
        app.on_event(ctrl('f'));
        type_text(&mut app, "new");
        app.on_event(key(KeyCode::Enter));
        app.tell(Update::SearchResults {
            nth: 0,
            query: "old".into(),
            room: Some("!a".into()),
            hits: vec![hit("!a", "$1", "old")],
        });
        assert!(
            app.overlays
                .get::<Search>()
                .is_some_and(|search| search.hits.is_empty() && search.waiting)
        );
    }

    #[test]
    fn results_for_the_same_words_in_the_other_place_are_dropped() {
        let mut app = chat();
        app.on_event(ctrl('f'));
        type_text(&mut app, "lunch");
        // This room first, then all chats.
        app.on_event(key(KeyCode::Enter));
        app.on_event(key(KeyCode::Tab));
        app.on_event(key(KeyCode::Enter));
        assert!(
            app.overlays
                .get::<Search>()
                .is_some_and(|search| search.searched == Some(("lunch".into(), true)))
        );
        // The room's answer comes late.
        app.tell(Update::SearchResults {
            nth: 0,
            query: "lunch".into(),
            room: Some("!a".into()),
            hits: vec![hit("!a", "$1", "lunch")],
        });
        assert!(
            app.overlays
                .get::<Search>()
                .is_some_and(|search| search.hits.is_empty() && search.waiting)
        );
    }

    fn spelling() -> App {
        let mut app = chat();
        app.set_speller(Arc::new(Words(&[
            "hello", "there", "this", "is", "fine", "the", "then",
        ])));
        app
    }

    #[test]
    fn finished_words_are_marked_and_tab_applies_a_correction() {
        let mut app = spelling();
        type_text(&mut app, "hello teh");
        assert!(
            app.misspelled().is_empty(),
            "the word still being typed is not marked"
        );
        type_text(&mut app, " ");
        assert_eq!(app.misspelled(), [(6, 9)]);
        assert!(
            app.spelling_rows().is_empty(),
            "no popup unless the cursor is on the word"
        );

        app.on_event(key(KeyCode::Left));
        let rows = app.spelling_rows();
        assert_eq!(rows[0].0, "there");
        assert!(rows.last().is_some_and(|row| row.0.starts_with("Ignore")));

        app.on_event(key(KeyCode::Down)); // starts choosing, on the first row
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Down)); // "the"
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.composer.text(), "hello the ");
        assert!(app.misspelled().is_empty());
    }

    #[test]
    fn a_word_changed_in_the_middle_gets_its_corrections_when_typing_pauses() {
        let mut app = spelling();
        type_text(&mut app, "hello teh there");
        for _ in 0.." there".len() {
            app.on_event(key(KeyCode::Left));
        }
        // On the word, by the cursor: its corrections at once.
        assert!(!app.spelling_rows().is_empty());
        // Changed there, key by key: marked, but no search of the
        // dictionaries at each key.
        type_text(&mut app, "x");
        assert_eq!(app.misspelled(), [(6, 10)]);
        assert!(app.spelling_rows().is_empty());
        app.spelling_paused();
        assert!(!app.spelling_rows().is_empty());
    }

    #[test]
    fn corrections_offered_for_a_text_that_was_replaced_do_no_harm() {
        let mut app = spelling();
        type_text(&mut app, "hello teh ");
        app.on_event(key(KeyCode::Left));
        assert!(!app.spelling_rows().is_empty());
        // The message box gets other text without a key (as when an
        // edit is given up for the user: its thread could not be opened).
        app.composer.set("ab");
        app.on_event(key(KeyCode::Tab));
        app.on_event(ctrl('w'));
        assert!(app.composer.cursor() <= app.composer.text().chars().count());

        // Where an update replaces it, the corrections go with the text.
        let mut app = spelling();
        app.compose = Compose::Edit {
            event_id: "$2".into(),
        };
        type_text(&mut app, "hello teh ");
        app.on_event(key(KeyCode::Left));
        assert!(!app.spelling_rows().is_empty());
        app.state.open_thread = Some("$1".into());
        app.tell(Update::ThreadFailed {
            room: "!a".into(),
            root: "$1".into(),
        });
        assert_eq!(app.composer.text(), "");
        assert!(app.spelling_rows().is_empty());
    }

    #[test]
    fn enter_still_sends_while_the_spelling_popup_is_open() {
        let mut app = spelling();
        type_text(&mut app, "teh ");
        app.on_event(key(KeyCode::Left));
        assert!(!app.spelling_rows().is_empty());
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Send { text, .. }] if text == "teh"));
    }

    #[test]
    fn the_word_being_typed_is_marked_with_its_corrections_once_typing_pauses() {
        let mut app = spelling();
        type_text(&mut app, "hello thre");
        // Still being typed: left alone, and the pause is asked for.
        assert!(app.misspelled().is_empty());
        assert!(
            app.take_effects()
                .iter()
                .any(|e| matches!(e, Effect::SpellingPause))
        );
        app.spelling_paused();
        assert_eq!(app.misspelled(), [(6, 10)]);
        // The cursor is at its end: its corrections are offered.
        assert!(!app.spelling_rows().is_empty());
        // Typing on: it waits again.
        type_text(&mut app, "e");
        assert!(app.misspelled().is_empty());
    }

    #[test]
    fn a_word_is_ignored_for_good_from_the_popup() {
        let mut app = spelling();
        type_text(&mut app, "hello Okafor ");
        assert_eq!(app.misspelled(), [(6, 12)]);
        app.on_event(key(KeyCode::Left));
        let ignore_row = app.spelling_rows().len() - 1;
        app.accept_spelling(ignore_row);
        assert!(app.misspelled().is_empty());
        assert_eq!(app.take_new_ignored_words(), ["okafor"]);
        assert!(app.take_new_ignored_words().is_empty());
    }

    #[test]
    fn colon_names_complete_to_emoji() {
        let mut app = chat();
        type_text(&mut app, "nice :tad");
        let Popup { title, rows, .. } = app.popup();
        assert_eq!(title, " emoji · Tab ");
        assert_eq!(rows[0], ("🎉".to_owned(), ":tada:".to_owned()));
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), "nice 🎉");

        // Times and smileys do not open the popup.
        app.composer.clear();
        type_text(&mut app, "at 10:30");
        assert!(app.emoji_matches().is_empty());
        app.composer.clear();
        type_text(&mut app, "ok :)");
        assert!(app.emoji_matches().is_empty());
    }

    #[test]
    fn a_bare_colon_offers_favourites() {
        let mut app = chat();
        type_text(&mut app, "hi :");
        assert_eq!(app.emoji_matches().len(), 6);
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), "hi 👍");
        // Enter does not take one: "hi :" and "haha :D" are messages.
        for text in ["hi :", "haha :D"] {
            app.composer.set(text);
            let commands = app.on_event(key(KeyCode::Enter));
            assert!(
                matches!(&commands[..], [Command::Send { text: sent, .. }] if sent == text),
                "{commands:?}"
            );
        }
    }

    fn grammar(start: usize, end: usize, text: &str, replacement: &str) -> GrammarMatch {
        GrammarMatch {
            start,
            end,
            text: text.into(),
            message: "Subject and verb do not agree".into(),
            replacements: vec![replacement.into()],
            spelling: false,
        }
    }

    #[test]
    fn languagetool_findings_are_marked_and_can_be_applied() {
        let mut app = spelling();
        app.set_pref("languagetool_url", "http://lt.test".into());
        type_text(&mut app, "this are fine");
        assert_eq!(app.take_grammar_request().as_deref(), Some("this are fine"));
        assert!(app.take_grammar_request().is_none(), "asked once per text");
        app.set_grammar("this are fine".into(), Ok(vec![grammar(5, 8, "are", "is")]));
        assert_eq!(app.grammar_marks(), [(5, 8)]);

        // Typing on keeps the finding; the new text is checked locally at once.
        type_text(&mut app, " teh ");
        assert_eq!(app.grammar_marks(), [(5, 8)]);
        assert_eq!(app.misspelled(), [(14, 17)]);
        assert!(app.take_grammar_request().is_some());

        app.composer.set_cursor(6);
        app.on_event(key(KeyCode::Left));
        let Popup { title, rows, .. } = app.popup();
        assert!(title.contains("Subject and verb"), "{title}");
        assert_eq!(rows[0].0, "is");
        assert_eq!(rows.len(), 1, "grammar findings have no ignore row");
        app.on_event(key(KeyCode::Tab));
        assert!(app.composer.text().starts_with("this is fine"));
    }

    #[test]
    fn an_unreachable_server_falls_back_to_the_built_in_check() {
        let mut app = spelling();
        app.set_pref("languagetool_url", "http://lt.test".into());
        type_text(&mut app, "teh ");
        let text = app.take_grammar_request().expect("a request");
        app.set_grammar(text, Err("cannot reach http://lt.test/v2/check".into()));
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("cannot reach"))
        );
        assert_eq!(app.misspelled(), [(0, 3)]);
    }

    #[test]
    fn the_languagetool_address_is_typed_in_the_settings_dialog() {
        let mut app = chat();
        app.on_event(key(KeyCode::F(2)));
        app.overlays.get_mut::<SettingsDialog>().unwrap().cursor =
            Setting::Pref("languagetool_url").index();
        assert_eq!(
            app.setting_value(Setting::Pref("languagetool_url")),
            "not set"
        );
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "http://lt");
        app.on_event(Event::Paste(".test:8010 ".into()));
        assert!(app.composer.is_empty());
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.languagetool_url, "http://lt.test:8010");
        assert!(app.state.config_dirty && app.overlays.is_open::<SettingsDialog>());

        // Esc while typing only cancels the typing.
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "xyz");
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.state.prefs.languagetool_url, "http://lt.test:8010");
        assert!(app.overlays.is_open::<SettingsDialog>());
    }

    #[test]
    fn the_section_picker_keeps_the_section_another_device_moved() {
        let mut app = chat();
        app.state.rooms.push(RoomEntry {
            id: "!c".into(),
            ..RoomEntry::default()
        });
        app.assign_section(&RoomKey::from("!a"), Some("Family"));
        app.assign_section(&RoomKey::from("!c"), Some("Work"));
        app.focus = Focus::Sidebar;
        app.cursor = Cursor::Room("!b".into());
        app.on_event(key(KeyCode::Char('g')));
        app.on_event(key(KeyCode::Down));
        let at = |app: &App| app.section_picker_row(app.section_picker_cursor());
        assert_eq!(at(&app), Some(SectionRow::Section("Work".into())));
        // Another device takes "Family" away: "Work" is the first row now.
        let accounts = app.state.accounts.clone();
        app.state
            .sections
            .remove("Family", &mut app.state.folded, &accounts);
        app.on_event(key(KeyCode::Enter));
        assert!(
            app.state.sections[0].name == "Work"
                && app.state.sections[0].rooms.contains(&RoomKey::from("!b")),
            "{:?}",
            app.state.sections
        );
    }

    #[test]
    fn rooms_go_into_own_sections_of_the_mixed_list() {
        let mut app = chat();
        app.focus = Focus::Sidebar;
        app.cursor = Cursor::Room("!b".into());
        app.on_event(key(KeyCode::Char('g')));
        assert!(!app.state.prefs.mixed_list, "who only looks keeps the list");
        // Only "New section…" so far.
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "Work");
        app.on_event(key(KeyCode::Enter));
        assert!(!app.overlays.is_open::<SectionPicker>() && app.state.config_dirty);
        assert!(
            app.state.prefs.mixed_list,
            "a room in an own section switches the mixed list on"
        );
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("mixed list"))
        );
        assert_eq!(
            app.sidebar_rows(),
            [
                SidebarRow::Header {
                    title: "Work".into()
                },
                SidebarRow::Room { index: 1 },
                SidebarRow::Header {
                    title: "CHATS".into()
                },
                SidebarRow::Room { index: 0 },
            ]
        );

        // The other room joins the same section through the list.
        app.cursor = Cursor::Room("!a".into());
        app.on_event(key(KeyCode::Char('g')));
        assert_eq!(app.section_picker_rows()[0], ("Work".to_owned(), false));
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.sections[0].rooms, ["!b", "!a"]);

        // A name that cannot be is refused, and the picker stays open.
        app.on_event(key(KeyCode::Char('g')));
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "pinned");
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<SectionPicker>());
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("taken"))
        );
        assert_eq!(app.state.sections.len(), 1);
    }

    #[test]
    fn rooms_of_an_own_section_are_put_in_an_order_of_one_s_own() {
        use mothrix_core::prefs::SortMode;
        let mut app = chat();
        app.focus = Focus::Sidebar;
        app.state.prefs.mixed_list = true;
        assert!(app.assign_section(&RoomKey::from("!b"), Some("Work")));
        assert!(app.assign_section(&RoomKey::from("!a"), Some("Work")));
        app.state.config_dirty = false;
        let rooms = |app: &App| -> Vec<SidebarRow> { app.sidebar_rows()[1..].to_vec() };
        let (a, b) = (SidebarRow::Room { index: 0 }, SidebarRow::Room { index: 1 });
        // By activity, as the server lists them.
        assert_eq!(rooms(&app), [a.clone(), b.clone()]);

        // The first press only turns the own order on: as they were put in.
        app.cursor = Cursor::Room("!b".into());
        app.on_event(key(KeyCode::Char('>')));
        assert_eq!(app.state.prefs.sort, SortMode::Own);
        assert!(app.state.config_dirty);
        assert_eq!(rooms(&app), [b.clone(), a.clone()]);
        assert_eq!(app.state.sections[0].rooms, ["!b", "!a"]);

        // Then the room moves, and the cursor with it; at the section's
        // end it stays.
        app.on_event(key(KeyCode::Char('>')));
        assert_eq!(app.state.sections[0].rooms, ["!a", "!b"]);
        assert_eq!(rooms(&app), [a.clone(), b.clone()]);
        assert_eq!(app.cursor.room().map(RoomKey::as_str), Some("!b"));
        app.on_event(key(KeyCode::Char('>')));
        assert_eq!(app.state.sections[0].rooms, ["!a", "!b"]);
        app.on_event(Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)));
        assert_eq!(app.state.sections[0].rooms, ["!b", "!a"]);
        app.on_event(key(KeyCode::Char('<')));
        assert_eq!(app.state.sections[0].rooms, ["!b", "!a"]);

        // A room of no own section has no place to move to.
        assert!(app.assign_section(&RoomKey::from("!a"), None));
        app.cursor = Cursor::Room("!a".into());
        app.notice = None;
        app.on_event(key(KeyCode::Char('<')));
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|notice| notice.contains("own sections"))
        );
        assert_eq!(app.state.sections[0].rooms, ["!b"]);
    }

    #[test]
    fn own_sections_are_not_used_outside_the_mixed_list() {
        let mut app = chat();
        app.assign_section(&RoomKey::from("!b"), Some("Work"));
        app.toggle_mixed_list();
        assert_eq!(
            app.sidebar_rows()[0],
            SidebarRow::Header {
                title: "ROOMS".into()
            }
        );
    }

    #[test]
    fn long_message_folding_is_a_setting() {
        let mut app = chat();
        assert_eq!(
            app.setting_value(Setting::Pref("long_messages")),
            "folded after 15 lines"
        );
        app.change_setting(Setting::Pref("long_messages"), true);
        app.change_setting(Setting::Pref("long_messages"), true);
        assert_eq!(
            (
                app.state.prefs.long_messages,
                app.setting_value(Setting::Pref("long_messages")).as_str()
            ),
            (0, "shown in full")
        );
    }

    #[test]
    fn the_section_manager_survives_sections_going_from_elsewhere() {
        let mut app = chat();
        app.assign_section(&RoomKey::from("!a"), Some("Work"));
        app.assign_section(&RoomKey::from("!b"), Some("Family"));
        app.open_section_manager(1);
        // Another device took the second one, then the first.
        app.assign_section(&RoomKey::from("!b"), None);
        app.on_event(key(KeyCode::Down));
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Char('r')));
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<SectionManager>());
        app.assign_section(&RoomKey::from("!a"), None);
        app.on_event(key(KeyCode::Down));
        assert!(!app.overlays.is_open::<SectionManager>());
    }

    #[test]
    fn sections_can_be_renamed_reordered_and_removed() {
        let mut app = chat();
        app.state.prefs.mixed_list = true;
        app.assign_section(&RoomKey::from("!a"), Some("Work"));
        app.assign_section(&RoomKey::from("!b"), Some("Family"));
        app.state.folded.toggle("Work");
        app.focus = Focus::Sidebar;
        app.on_event(key(KeyCode::Char('G')));
        assert!(app.overlays.is_open::<SectionManager>());

        // Move "Work" below "Family".
        app.on_event(key(KeyCode::Char('J')));
        let names = |app: &App| -> Vec<String> {
            app.state
                .sections
                .iter()
                .map(|section| section.name.clone())
                .collect()
        };
        assert_eq!(names(&app), ["Family", "Work"]);
        assert_eq!(
            app.overlays
                .get::<SectionManager>()
                .map(|manager| manager.cursor),
            Some(1)
        );

        // Rename it; a taken name is refused, and folding follows the name.
        app.on_event(key(KeyCode::Char('r')));
        app.on_event(ctrl('u'));
        type_text(&mut app, "family");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(names(&app), ["Family", "Work"]);
        app.on_event(ctrl('u'));
        type_text(&mut app, "Job");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(names(&app), ["Family", "Job"]);
        assert!(app.state.folded.contains("Job") && !app.state.folded.contains("Work"));
        assert_eq!(app.state.sections[1].rooms, ["!a"]);

        // Remove it: asked first, since a chat goes back to the general
        // list; the same key again is yes.
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(names(&app), ["Family", "Job"]);
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(names(&app), ["Family"]);
        // The button's click asks and answers the same way.
        app.edit_section(SectionEdit::Delete(0));
        assert_eq!(names(&app), ["Family"]);
        app.edit_section(SectionEdit::Delete(0));
        assert!(!app.overlays.is_open::<SectionManager>() && app.state.sections.is_empty());
    }

    #[test]
    fn removing_a_section_that_holds_something_is_asked_and_any_other_key_keeps_it() {
        let mut app = chat();
        app.assign_section(&RoomKey::from("!a"), Some("Work"));
        app.assign_section(&RoomKey::from("!b"), Some("Work/Clients"));
        app.assign_section(&RoomKey::from("!c"), Some("Family"));
        let names = |app: &App| -> Vec<String> {
            app.state
                .sections
                .iter()
                .map(|section| section.name.clone())
                .collect()
        };
        let asked = |app: &App| {
            app.overlays
                .get::<SectionManager>()
                .and_then(|manager| manager.removing.clone())
        };
        let before = names(&app);
        let work = before.iter().position(|name| name == "Work").unwrap();
        app.open_section_manager(work);

        assert_eq!(
            app.removal_question("Work").as_deref(),
            Some("Remove \"Work\" and its subsection? Their 2 chats go back to the general list.")
        );
        assert_eq!(
            app.removal_question("Family").as_deref(),
            Some("Remove \"Family\"? Its chat goes back to the general list.")
        );
        for code in [KeyCode::Char('d'), KeyCode::Delete] {
            // Any other key is no, and does nothing else: the cursor
            // stays, the dialog too.
            for other in [
                KeyCode::Down,
                KeyCode::Char('n'),
                KeyCode::Esc,
                KeyCode::Enter,
            ] {
                app.on_event(key(code));
                assert_eq!(names(&app), before, "{code:?} only asks");
                assert_eq!(asked(&app).as_deref(), Some("Work"));
                app.on_event(key(other));
                assert_eq!(asked(&app), None, "{other:?}");
                assert_eq!(names(&app), before, "{other:?}");
                let manager = app.overlays.get::<SectionManager>().unwrap();
                assert_eq!(manager.cursor, work, "{other:?}");
                assert!(manager.renaming.is_none(), "{other:?}");
            }
        }
        // No longer asked: the key asks anew, and does not remove.
        app.on_event(key(KeyCode::Char('d')));
        assert_eq!(names(&app), before);
        // `y` is yes: the subsection goes with it.
        app.on_event(key(KeyCode::Char('y')));
        assert_eq!(names(&app), ["Family"]);
        assert_eq!(asked(&app), None);
        // `y` alone removes nothing.
        app.on_event(key(KeyCode::Char('y')));
        assert_eq!(names(&app), ["Family"]);
    }

    #[test]
    fn languagetool_languages_are_typed_in_the_settings_dialog() {
        let mut app = spelling();
        app.on_event(key(KeyCode::F(2)));
        app.overlays.get_mut::<SettingsDialog>().unwrap().cursor =
            Setting::Pref("languagetool_languages").index();
        assert_eq!(
            app.setting_value(Setting::Pref("languagetool_languages")),
            "any (detected)"
        );
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "de, en");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.languagetool_languages, ["de-DE", "en-US"]);
        assert_eq!(
            app.setting_value(Setting::Pref("languagetool_languages")),
            "de-DE, en-US"
        );
        assert!(app.state.config_dirty);
        // Emptying it goes back to detecting.
        app.on_event(key(KeyCode::Enter));
        app.on_event(ctrl('u'));
        app.on_event(key(KeyCode::Enter));
        assert!(app.state.prefs.languagetool_languages.is_empty());
    }

    #[test]
    fn enter_applies_a_correction_once_one_is_chosen() {
        let mut app = spelling();
        type_text(&mut app, "teh ");
        app.on_event(key(KeyCode::Left));
        assert_eq!(app.popup().selected, None, "nothing is highlighted yet");
        // Down chooses the first correction; Enter then applies it
        // instead of sending.
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.popup().selected, Some(0));
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty());
        assert_eq!(app.composer.text(), "there ");
        // With nothing left to correct, Enter sends again.
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(matches!(&commands[..], [Command::Send { text, .. }] if text == "there"));
    }

    #[test]
    fn the_paid_service_account_is_set_in_the_dialog_and_the_key_stays_hidden() {
        let mut app = chat();
        app.on_event(key(KeyCode::F(2)));
        app.overlays.get_mut::<SettingsDialog>().unwrap().cursor =
            Setting::Pref("languagetool_api_key").index();
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "secret-key");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.state.prefs.languagetool_api_key, "secret-key");
        assert_eq!(
            app.setting_value(Setting::Pref("languagetool_api_key")),
            "set (hidden)"
        );
        app.on_event(key(KeyCode::Up));
        app.on_event(key(KeyCode::Enter));
        type_text(&mut app, "me@example.org");
        app.on_event(key(KeyCode::Enter));
        assert_eq!(
            app.setting_value(Setting::Pref("languagetool_username")),
            "me@example.org"
        );
    }

    #[test]
    fn spell_check_can_be_switched_off() {
        let mut app = spelling();
        type_text(&mut app, "teh ");
        assert!(!app.misspelled().is_empty());
        app.change_setting(Setting::Pref("spellcheck"), true);
        assert!(app.misspelled().is_empty());
        assert_eq!(app.setting_value(Setting::Pref("spellcheck")), "off");
    }

    #[test]
    fn join_and_leave_messages_can_be_hidden() {
        let mut app = chat();
        assert_eq!(app.setting_value(Setting::Pref("room_events")), "shown");
        app.change_setting(Setting::Pref("room_events"), true);
        assert!(!app.state.prefs.room_events);
    }
}
