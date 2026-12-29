// SPDX-License-Identifier: MPL-2.0

//! Drawing. Every draw also records the clickable regions in [`App::hits`],
//! so mouse handling always matches what is on screen.

use chrono::{Local, TimeZone};
use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Alignment, Constraint, Layout, Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Clear, Paragraph},
};
use unicode_width::UnicodeWidthStr;

pub(crate) mod conversation;

pub(crate) use conversation::can_expand;
use conversation::{Options, wrap};

use crate::{
    app::{
        AccountsDialog, App, Badge, Bar, BarAction, CELL_WIDTH, Compose, EmojiPicker, Focus,
        Forward, GridRow, Hit, HitAction, KeysDialog, Overlay, PickFor, RecoveryKey, ResetPrompt,
        RoomInfo, RoomMenu, Search, SectionEdit, SectionManager, SectionPicker, Setting,
        SettingsDialog, SidebarRow, SpellLanguages, TextSelect,
    },
    codeblock::{self, Segment},
    inline,
    input::{Input, grapheme_cells},
    keys::Act,
    matrix::SyncStatus,
    model::{Item, ItemKind, Poll, VerifyState},
    pictures::{Drawn, Placement},
    room_key::RoomKey,
    theme::Theme,
    verify::VerifyInput,
};

const MAX_COMPOSER_ROWS: usize = 5;
/// Shown in place of a dialog the terminal has no room for.
pub(crate) const TOO_SMALL: &str = " Terminal too small for this dialog: enlarge it, or Esc ";
const JUMP_LABEL: &str = " ↓ jump to newest ";
const POLL_BUTTON: &str = " + poll ";
const FILE_BUTTON: &str = " + file ";
const EMOJI_BUTTON: &str = " + emoji ";
const FORMAT_BUTTON: &str = " + format ";

pub fn draw(frame: &mut Frame, app: &mut App) {
    app.hits.clear();
    app.pictures.start_frame();
    app.ensure_logo();
    // The line about a dialog that did not fit goes with the dialog,
    // whichever way it closed (Esc, a click beside it, the other side
    // ending a verification).
    if app.overlays.is_empty() && app.notice.as_deref() == Some(TOO_SMALL.trim()) {
        app.notice = None;
    }
    let area = frame.area();
    let [main, status] = Layout::vertical([Constraint::Min(3), Constraint::Length(1)]).areas(area);

    app.screen_width = area.width;
    let columns = crate::app::columns(area.width, &app.state.prefs);
    let sidebar_width = columns.list;
    let panel_width = if app.panel.is_some() {
        columns.panel
    } else {
        0
    };
    let [sidebar, right, panel] = Layout::horizontal([
        Constraint::Length(sidebar_width),
        Constraint::Min(20),
        Constraint::Length(panel_width),
    ])
    .areas(main);
    if panel_width == 0 && app.focus == Focus::Panel {
        app.focus = Focus::Composer;
    }

    let composer_rows = composer_layout(
        app.composer.text(),
        app.composer.cursor(),
        right.width.saturating_sub(4),
    )
    .0
    .len();
    let composer_height = composer_rows.clamp(1, MAX_COMPOSER_ROWS) as u16 + 2;
    let [timeline, composer] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(composer_height)]).areas(right);

    if sidebar_width > 0 {
        draw_sidebar(frame, app, sidebar);
        // Its right edge can be dragged.
        app.hits.push(Hit {
            rect: Rect {
                x: sidebar.right().saturating_sub(1),
                width: 1,
                ..sidebar
            },
            action: HitAction::Border(crate::app::Border::List),
        });
    } else {
        app.sidebar_area = Rect::default();
    }
    draw_timeline(frame, app, timeline);
    record_timeline(frame, app);
    draw_composer(frame, app, composer);
    if panel_width > 0 {
        draw_info_panel(frame, app, panel);
    } else {
        app.panel_unseen = false;
    }
    draw_mentions(frame, app, composer);
    draw_status(frame, app, status);
    draw_overlays(frame, app, area);
    scrub(frame.buffer_mut());
    if cfg!(windows) {
        keycaps_as_digits(frame.buffer_mut());
    }
}

/// Draw `widget` in the part of `rect` that is on the screen, if any.
/// ratatui's widgets write where they are told and panic outside the
/// screen; a dialog laid out for more rows than a small or just shrunk
/// terminal has must lose those rows, not end the program. All drawing
/// here goes through this.
fn put(frame: &mut Frame, widget: impl ratatui::widgets::Widget, rect: Rect) {
    let rect = rect.intersection(frame.area());
    if !rect.is_empty() {
        frame.render_widget(widget, rect);
    }
}

/// The row `offset` lines down in a dialog's inside, or nothing where the
/// dialog (cut to a low terminal) has no such row.
fn line_at(inner: Rect, offset: u16) -> Rect {
    Rect {
        y: inner.y.saturating_add(offset),
        height: u16::from(offset < inner.height),
        ..inner
    }
}

/// Keep the conversation's text as it was drawn, for copying a part of it
/// (`App::timeline_text`), and mark the cells a drag passed over, but for
/// those of pictures. The cell after a wide character is kept empty, so
/// that it adds no space.
fn record_timeline(frame: &mut Frame, app: &mut App) {
    let area = app.timeline_text.area.intersection(frame.area());
    let marked = Style::new()
        .fg(app.theme.selection_fg)
        .bg(app.theme.selection_bg);
    let buffer = frame.buffer_mut();
    let mut rows = Vec::with_capacity(usize::from(area.height));
    for y in area.top()..area.bottom() {
        let mut row = Vec::with_capacity(usize::from(area.width));
        let mut hidden = 0;
        for x in area.left()..area.right() {
            let cell = &mut buffer[(x, y)];
            if hidden > 0 {
                hidden -= 1;
                row.push(String::new());
            } else {
                hidden = cell.symbol().width().saturating_sub(1);
                row.push(
                    cell.symbol()
                        .chars()
                        .filter(|c| !unsafe_on_screen(*c))
                        .collect(),
                );
            }
            // A picture is not marked: its cells stay as they are.
            if app.drag.is_some_and(|drag| drag.covers(Position { x, y }))
                && !app.pictures.holds(x, y, cell.symbol())
            {
                cell.set_style(marked);
            }
        }
        rows.push(row);
    }
    app.timeline_text.area = area;
    app.timeline_text.rows = rows;
}

/// Take out of the finished screen what would not be shown but obeyed.
/// Names, messages, topics and link previews are other people's text, and
/// ratatui hands a control character in them to the terminal as it is: an
/// escape sequence in a room's name could then write the clipboard or
/// answer as if typed. Bidi overrides go too, since they let a text show
/// in another order than it has. This is the one place every text passes,
/// whoever drew it.
fn scrub(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        let symbol = cell.symbol();
        if !symbol.contains(unsafe_on_screen) {
            continue;
        }
        let kept: String = symbol.chars().filter(|c| !unsafe_on_screen(*c)).collect();
        let shown = match (kept.is_empty(), symbol) {
            (false, _) => kept,
            // A tab or a line end is just space; the rest shows as unknown.
            (true, "\t" | "\r" | "\n" | "\r\n") => " ".to_owned(),
            (true, _) => "\u{fffd}".to_owned(),
        };
        cell.set_symbol(&shown);
    }
}

/// Keycap emoji (1️⃣: a digit, VS16 and the enclosing keycap) as a
/// digit in a dark circle, for Windows: Windows Terminal and the console
/// take the digit from the text font and show it bare, a "1" no one can
/// tell from text. What is copied stays the emoji (the conversation's
/// text is recorded before this). "#️⃣" and "*️⃣" have no such circle and
/// show as they did, and so does 🔟, which is one emoji of its own.
fn keycaps_as_digits(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        if let Some(digit) = keycap_digit(cell.symbol()) {
            cell.set_symbol(digit);
        }
    }
}

/// The circled digit for a keycap emoji, with or without its VS16.
fn keycap_digit(symbol: &str) -> Option<&'static str> {
    const DIGITS: [&str; 10] = ["⓿", "❶", "❷", "❸", "❹", "❺", "❻", "❼", "❽", "❾"];
    let rest = symbol.strip_suffix('\u{20E3}')?;
    let rest = rest.strip_suffix('\u{FE0F}').unwrap_or(rest);
    let mut chars = rest.chars();
    let digit = chars.next()?.to_digit(10)?;
    chars.next().is_none().then(|| DIGITS[digit as usize])
}

/// Control characters (C0, C1, DEL) and the bidi embeddings, overrides and
/// isolates.
fn unsafe_on_screen(c: char) -> bool {
    crate::message::obeyed(c)
}

/// The dialogs and menus over the main screen, the one on top last. Each
/// covers all that is under it: a click outside goes to it (and closes it,
/// where it closes that way), never to what is underneath.
fn draw_overlays(frame: &mut Frame, app: &mut App, area: Rect) {
    let overlays: Vec<Overlay> = app.overlays.iter().cloned().collect();
    app.overlay_unseen = false;
    for overlay in overlays {
        // What the last one drawn (the one on top, which gets the keys)
        // says counts.
        app.overlay_unseen = false;
        app.hits.push(Hit {
            rect: area,
            action: if overlay.closes_on_outside_click() {
                HitAction::CloseDialogs
            } else {
                HitAction::Blocked
            },
        });
        match overlay {
            Overlay::Settings(settings) => draw_settings(frame, app, area, &settings),
            Overlay::Accounts(state) => draw_accounts(frame, app, area, state),
            Overlay::RoomInfo(info) => draw_room_info(frame, app, area, info),
            Overlay::Forward(forward) => draw_forward(frame, app, area, forward),
            Overlay::RecoveryKey(RecoveryKey(key)) => draw_recovery(frame, app, area, &key),
            Overlay::ResetPrompt(ResetPrompt(input, _)) => draw_reset(frame, app, area, &input),
            Overlay::RoomMenu(menu) => draw_room_menu(frame, app, area, menu),
            Overlay::SectionManager(manager) => draw_section_manager(frame, app, area, manager),
            Overlay::SectionPicker(picker) => draw_sections(frame, app, area, picker),
            Overlay::Search(search) => draw_search(frame, app, area, search),
            Overlay::Verify(state) => draw_verify(frame, app, area, state),
            Overlay::EmojiPicker(picker) => draw_emoji_picker(frame, app, area, picker),
            Overlay::Help(help) => draw_help(frame, app, area, help),
            Overlay::FormatMenu(menu) => draw_format_menu(frame, app, area, menu),
            Overlay::TextSelect(select) => draw_text_select(frame, app, area, &select),
            Overlay::SpellLanguages(list) => draw_spell_languages(frame, app, area, &list),
            Overlay::Keys(dialog) => draw_keys(frame, app, area, &dialog),
            Overlay::RoomSettings(dialog) => draw_room_settings(frame, app, area, &dialog),
            Overlay::EditHistory(dialog) => draw_edit_history(frame, app, area, &dialog),
            Overlay::Drafts(dialog) => draw_drafts(frame, app, area, &dialog),
            Overlay::Polls(dialog) => draw_polls(frame, app, area, &dialog),
            Overlay::Reminders(dialog) => draw_reminders(frame, app, area, &dialog),
        }
    }
}

/// The terminal is too small for the dialog on top (or for all it has to
/// show before it is answered): say so in the middle of the screen, and
/// tell the app, which then gives the dialog no key but Esc. A dialog
/// nobody sees must not take an Enter as its answer.
fn unseen(frame: &mut Frame, app: &mut App, area: Rect) {
    app.overlay_unseen = true;
    let style = Style::new()
        .fg(app.theme.selection_fg)
        .bg(app.theme.selection_bg);
    let text = fit(TOO_SMALL, area.width as usize);
    let row = Rect {
        y: area.y + area.height / 2,
        height: 1.min(area.height),
        width: (text.width() as u16).min(area.width),
        ..area
    };
    put(frame, Clear, row);
    put(frame, Paragraph::new(Span::styled(text, style)), row);
}

fn panel<'a>(theme: &Theme, focused: bool) -> Block<'a> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { theme.accent } else { theme.border }))
}

/// Cut `text` to at most `width` terminal cells, marking the cut with `…`.
/// A tab or a line end in it (a name, a topic, a line of a message)
/// becomes a space: the terminal library draws no control character, and
/// the words on both sides of it would stand together.
fn fit(text: &str, width: usize) -> String {
    let spaced;
    let text = if text.contains(['\t', '\n', '\r']) {
        spaced = text.replace(['\t', '\n', '\r'], " ");
        spaced.as_str()
    } else {
        text
    };
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in text.chars() {
        let w = crate::inline::cells(c);
        if used + w + 1 > width {
            break;
        }
        out.push(c);
        used += w;
    }
    out.push('…');
    out
}

// ---------------------------------------------------------------------------
// Sidebar
// ---------------------------------------------------------------------------

fn draw_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let focused = app.focus == Focus::Sidebar;
    let block = panel(&theme, focused).title(Line::from(Span::styled(
        " mothrix ",
        Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
    )));
    let inner = block.inner(area);
    put(frame, block, area);
    app.sidebar_area = area;
    if inner.width < 6 || inner.height < 2 {
        return;
    }

    // Bottom line: the sort order (click to change) and key hints.
    let footer = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    let sort_label = format!(" sort: {} ", app.state.prefs.sort.label());
    // Next to it: only unread chats, or all of them.
    let unread_label = if app.state.unread_only {
        " ● unread "
    } else {
        " ○ unread "
    };
    let unread_style = if app.state.unread_only {
        Style::new().fg(theme.unread).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme.dim)
    };
    let gap = (inner.width as usize).saturating_sub(sort_label.width() + unread_label.width());
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(sort_label.clone(), Style::new().fg(theme.accent)),
            Span::raw(" ".repeat(gap)),
            Span::styled(unread_label, unread_style),
        ])),
        footer,
    );
    let unread_width = (unread_label.width() as u16).min(footer.width);
    app.hits.push(Hit {
        rect: Rect {
            x: footer.right() - unread_width,
            width: unread_width,
            ..footer
        },
        action: HitAction::ToggleUnread,
    });
    app.hits.push(Hit {
        rect: Rect {
            width: (sort_label.width() as u16).min(footer.width),
            ..footer
        },
        action: HitAction::NextSort,
    });

    let mut list = Rect {
        height: inner.height - 1,
        ..inner
    };
    // With several accounts: a row of tabs, "all" and one per account.
    if app.state.accounts.len() > 1 && list.height > 2 {
        let tabs = account_tabs(app, list.width as usize);
        let mut spans = Vec::new();
        let mut x = list.x;
        for (label, filter, unread) in tabs {
            let chosen = app.state.account_filter == filter;
            let mut style = Style::new().fg(if chosen { theme.accent } else { theme.dim });
            if chosen {
                style = style.add_modifier(Modifier::BOLD | Modifier::UNDERLINED);
            } else if unread {
                style = style.fg(theme.unread).add_modifier(Modifier::BOLD);
            }
            let width = label.width() as u16 + 2;
            app.hits.push(Hit {
                rect: Rect {
                    x,
                    y: list.y,
                    width: width.min(list.right().saturating_sub(x)),
                    height: 1,
                },
                action: HitAction::AccountTab(filter),
            });
            x += width;
            spans.push(Span::raw(" "));
            spans.push(Span::styled(label, style));
            spans.push(Span::raw(" "));
        }
        put(
            frame,
            Paragraph::new(Line::from(spans)),
            Rect { height: 1, ..list },
        );
        list = Rect {
            y: list.y + 1,
            height: list.height - 1,
            ..list
        };
    }
    if app.filtering || !app.filter.is_empty() {
        let (query, column) = app.filter.view((list.width as usize).saturating_sub(3));
        let line = Line::from(vec![
            Span::styled(" / ", Style::new().fg(theme.accent)),
            Span::styled(query, Style::new().fg(theme.fg)),
        ]);
        put(frame, Paragraph::new(line), Rect { height: 1, ..list });
        if app.filtering && focused {
            frame.set_cursor_position((list.x + 3 + column, list.y));
        }
        list = Rect {
            y: list.y + 1,
            height: list.height.saturating_sub(1),
            ..list
        };
    }
    if list.height == 0 {
        return;
    }

    let lines = app.sidebar_lines();
    if lines.is_empty() {
        let text = if !app.filter.is_empty() {
            "No match"
        } else if app.state.unread_only {
            "Nothing unread"
        } else if app.account().sync == SyncStatus::Connecting {
            "Loading rooms…"
        } else {
            "No rooms yet"
        };
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {text}"), Style::new().fg(theme.dim))),
            list,
        );
        return;
    }

    let height = list.height as usize;
    app.follow_sidebar_cursor(&lines, height);
    let width = list.width as usize;
    let bold = Modifier::BOLD;
    let badge_style = |badge: Badge| {
        Style::new()
            .fg(if badge.is_mention() {
                theme.mention
            } else {
                theme.unread
            })
            .add_modifier(bold)
    };
    for (offset, line) in lines
        .into_iter()
        .skip(app.sidebar_scroll)
        .take(height)
        .enumerate()
    {
        let rect = Rect {
            y: list.y + offset as u16,
            height: 1,
            ..list
        };
        let indent = if line.indent { "  " } else { "" };
        let arrow = if line.folded { "▸" } else { "▾" };
        let badge = line.badge.text();
        // The cursor on a header (J, K, z), as on a room.
        let mark = match &line.action {
            HitAction::ToggleSection(_) if focused && app.cursor.is_on(&line) => "›",
            _ => " ",
        };
        let drawn = match &line.row {
            SidebarRow::Header { title: _ } => Line::from(Span::styled(
                format!("{mark}{indent}{arrow} {}", line.label),
                Style::new().fg(theme.dim).add_modifier(bold),
            )),
            SidebarRow::Folded { rooms, .. } => {
                let head = format!("{mark}{indent}{arrow} {} ", line.label);
                let count = rooms.to_string();
                let gap = width.saturating_sub(head.width() + count.width() + badge.width());
                Line::from(vec![
                    Span::styled(head, Style::new().fg(theme.dim).add_modifier(bold)),
                    Span::styled(count, Style::new().fg(theme.dim)),
                    Span::raw(" ".repeat(gap)),
                    Span::styled(badge, badge_style(line.badge)),
                ])
            }
            SidebarRow::Account { index: account } => {
                let state = match &app.state.accounts[*account].sync {
                    SyncStatus::Online => Span::raw(""),
                    SyncStatus::Connecting => Span::styled("○ ", Style::new().fg(theme.dim)),
                    SyncStatus::Offline => Span::styled("● ", Style::new().fg(theme.unread)),
                    SyncStatus::Error(_) => Span::styled("✗ ", Style::new().fg(theme.error)),
                };
                let room_for_name =
                    width.saturating_sub(3 + state.content.width() + badge.width() + 2);
                let head = format!("{arrow} {} ", fit(&line.label, room_for_name));
                let rule =
                    width.saturating_sub(1 + head.width() + state.content.width() + badge.width());
                Line::from(vec![
                    Span::raw(mark),
                    Span::styled(head, Style::new().fg(theme.accent).add_modifier(bold)),
                    state,
                    Span::styled("─".repeat(rule), Style::new().fg(theme.border)),
                    Span::styled(badge, badge_style(line.badge)),
                ])
            }
            SidebarRow::Room { index } => {
                let room = &app.state.rooms[*index];
                let is_open = app.state.open_room.as_ref() == Some(&room.id);
                let is_cursor = focused && app.cursor.is_on(&line);
                let marker = if is_open {
                    "▌"
                } else if is_cursor {
                    "›"
                } else {
                    " "
                };
                let icon = if room.is_dm { "@ " } else { "# " };
                let name_width =
                    width.saturating_sub(1 + indent.len() + icon.width() + badge.width());
                let name = fit(&line.label, name_width);
                let padding = " ".repeat(name_width.saturating_sub(name.width()));

                let muted = room.notify == crate::model::Notify::Mute;
                let mut base = Style::new().fg(if muted { theme.dim } else { theme.fg });
                if is_open {
                    base = base.bg(theme.selection_bg).fg(theme.selection_fg);
                }
                let mut name_style = base;
                if !line.badge.is_empty() {
                    name_style = name_style.add_modifier(bold);
                }
                if is_cursor {
                    name_style = name_style.add_modifier(Modifier::UNDERLINED);
                }
                Line::from(vec![
                    Span::styled(marker, base.fg(theme.accent)),
                    Span::styled(indent, base),
                    Span::styled(icon, base.fg(theme.dim)),
                    Span::styled(name, name_style),
                    Span::styled(padding, base),
                    Span::styled(badge, base.patch(badge_style(line.badge))),
                ])
            }
        };
        put(frame, Paragraph::new(drawn), rect);
        app.hits.push(Hit {
            rect,
            action: line.action,
        });
    }
}

/// The account tabs that fit into `width` cells: (label, what it shows,
/// whether something unread waits there). Names are cut to share the room.
fn account_tabs(app: &App, width: usize) -> Vec<(String, Option<usize>, bool)> {
    let count = app.state.accounts.len();
    // "all" and two cells of padding per tab.
    let for_names = width.saturating_sub(5 + 2 * count);
    let longest = (for_names / count.max(1)).max(1);
    let mut tabs = vec![("all".to_owned(), None, false)];
    for (index, account) in app.state.accounts.iter().enumerate() {
        tabs.push((
            fit(&account.label, longest),
            Some(index),
            !app.account_unread(index).is_empty(),
        ));
    }
    tabs
}

// ---------------------------------------------------------------------------
// Timeline
// ---------------------------------------------------------------------------

/// The strip of buttons for the selected message: (label, action) pairs.
fn bar_buttons(app: &App) -> (Option<&'static str>, Vec<(String, BarAction)>) {
    let Some(item) = app.selected_item() else {
        return (None, Vec::new());
    };
    match app.bar {
        Bar::Actions => {
            let mut buttons: Vec<(String, BarAction)> = app
                .message_actions(item)
                .into_iter()
                .map(|offer| match offer.key {
                    Some(key) => (format!("{key} {}", offer.label), offer.action),
                    None => (offer.label.to_owned(), offer.action),
                })
                .collect();
            buttons.push(("Esc Close".to_owned(), BarAction::Cancel));
            (None, buttons)
        }
        Bar::Emoji => {
            let mut buttons: Vec<(String, BarAction)> = app
                .quick_reactions()
                .into_iter()
                .enumerate()
                .map(|(index, emoji)| (format!("{} {emoji}", index + 1), BarAction::Emoji(emoji)))
                .collect();
            buttons.push(("0 More…".to_owned(), BarAction::MoreEmoji));
            buttons.push(("Esc Back".to_owned(), BarAction::Cancel));
            (None, buttons)
        }
        Bar::Vote => {
            let ItemKind::Poll(poll) = &item.kind else {
                return (None, Vec::new());
            };
            // The first nine, by number; a mark on what one chose.
            let mut buttons: Vec<(String, BarAction)> = poll
                .answers
                .iter()
                .take(9)
                .enumerate()
                .map(|(index, answer)| {
                    let mark = if answer.self_voted { "●" } else { "○" };
                    let text = fit(&answer.text, 24);
                    (
                        format!("{} {mark} {text}", index + 1),
                        BarAction::VoteFor(answer.id.clone()),
                    )
                })
                .collect();
            buttons.push(("Esc Back".to_owned(), BarAction::Cancel));
            (None, buttons)
        }
        Bar::ConfirmDelete => (
            Some("Delete this message?"),
            vec![
                ("Enter Delete".to_owned(), BarAction::ConfirmDelete),
                ("Esc Cancel".to_owned(), BarAction::Cancel),
            ],
        ),
        Bar::ConfirmEndPoll => (
            Some("End this poll for everyone?"),
            vec![
                ("Enter End poll".to_owned(), BarAction::ConfirmEndPoll),
                ("Esc Cancel".to_owned(), BarAction::Cancel),
            ],
        ),
    }
}

/// Where the strip's buttons go at `width`: each one's row and column, and
/// how many rows that takes. The question starts the first row; a button
/// that does not fit the rest of a row starts the next one.
fn bar_places(
    question: Option<&str>,
    buttons: &[(String, BarAction)],
    width: usize,
) -> (Vec<(usize, usize)>, usize) {
    let mut row = 0;
    let mut column = 1 + question.map_or(0, |question| question.width() + 2);
    let mut places = Vec::with_capacity(buttons.len());
    for (label, _) in buttons {
        let button = label.width() + 2;
        if column > 1 && column + button > width {
            row += 1;
            column = 1;
        }
        places.push((row, column));
        column += button + 1;
    }
    (places, row + 1)
}

/// The strip of the selected message in `rect`, as many rows as it has;
/// buttons on rows past it are left out.
fn draw_bar(frame: &mut Frame, app: &mut App, rect: Rect) {
    let theme = app.theme;
    let (question, buttons) = bar_buttons(app);
    let (places, rows) = bar_places(question, &buttons, rect.width as usize);
    let mut lines: Vec<Vec<Span>> = vec![vec![Span::raw(" ")]; rows];
    if let Some(question) = question {
        lines[0].push(Span::styled(question, Style::new().fg(theme.unread)));
        lines[0].push(Span::raw("  "));
    }
    for ((label, action), (row, column)) in buttons.into_iter().zip(places) {
        if row >= rect.height as usize {
            break;
        }
        let text = format!(" {label} ");
        let width = (text.width() as u16).min(rect.width.saturating_sub(column as u16));
        app.hits.push(Hit {
            rect: Rect {
                x: rect.x + column as u16,
                y: rect.y + row as u16,
                width,
                height: 1,
            },
            action: HitAction::Bar(action),
        });
        lines[row].push(Span::styled(
            text,
            Style::new().fg(theme.selection_fg).bg(theme.selection_bg),
        ));
        lines[row].push(Span::raw(" "));
    }
    let lines: Vec<Line> = lines.into_iter().map(Line::from).collect();
    put(frame, Paragraph::new(lines), rect);
}

/// How many rows the selected message's strip takes at `width`.
fn bar_height(app: &App, width: u16) -> usize {
    let (question, buttons) = bar_buttons(app);
    bar_places(question, &buttons, width as usize).1
}

fn draw_timeline(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let mut block = panel(&theme, app.focus == Focus::Timeline);
    let mut back: Option<u16> = None;
    let mut room_title: Option<u16> = None;
    if let Some(room) = app.open_room_entry() {
        let mut title = Vec::new();
        if app.state.open_thread.is_some() {
            // The way back to the room, also for the mouse.
            let label = if app.state.open_thread.as_deref() == Some(crate::matrix::PINNED_VIEW) {
                " ← Pinned in"
            } else {
                " ← Thread in"
            };
            back = Some(label.width() as u16);
            title.push(Span::styled(
                label,
                Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
            ));
        }
        let name = format!(
            " {} ",
            fit(&room.name, area.width.saturating_sub(6) as usize / 2)
        );
        room_title = Some(name.width() as u16);
        title.push(Span::styled(
            name,
            Style::new().fg(theme.fg).add_modifier(Modifier::BOLD),
        ));
        let topic = room.topic.lines().next().unwrap_or_default().trim();
        if !topic.is_empty() && back.is_none() {
            let room_width = title[0].content.width();
            let space = (area.width as usize).saturating_sub(room_width + 6);
            title.push(Span::styled(
                format!("{} ", fit(topic, space)),
                Style::new().fg(theme.dim),
            ));
        }
        block = block.title(Line::from(title));
    }
    if !app.viewport.at_bottom() {
        block = block.title_bottom(
            Line::from(Span::styled(JUMP_LABEL, Style::new().fg(theme.unread)))
                .alignment(Alignment::Right),
        );
    }
    if let Some(who) = crate::message::typing_line(&app.state.typing) {
        let room = (area.width as usize).saturating_sub(JUMP_LABEL.width() + 6);
        block = block.title_bottom(Line::from(Span::styled(
            format!(" {} ", fit(&who, room)),
            Style::new().fg(theme.dim).add_modifier(Modifier::ITALIC),
        )));
    }
    let inner = block.inner(area);
    put(frame, block, area);
    app.timeline_area = area;
    app.timeline_text.area = inner;
    app.hits.push(Hit {
        rect: area,
        action: HitAction::FocusTimeline,
    });
    // The room's name opens its info beside the conversation.
    if let Some(name) = room_title {
        let x = area.x + 1 + back.unwrap_or(0);
        app.hits.push(Hit {
            rect: Rect {
                x,
                y: area.y,
                width: name.min(area.right().saturating_sub(x + 1)),
                height: 1,
            },
            action: HitAction::ToggleInfoPanel,
        });
    }
    if let Some(width) = back {
        app.hits.push(Hit {
            rect: Rect {
                x: area.x + 1,
                y: area.y,
                width: width.min(area.width.saturating_sub(2)),
                height: 1,
            },
            action: HitAction::CloseThread,
        });
    }
    if inner.width < 10 || inner.height == 0 {
        return;
    }

    if app.state.open_room.is_none() {
        // The start screen: the logo (or the text moth), the name, and how
        // to begin.
        let mut hint: Vec<Line> = Vec::new();
        let fits = |rows: usize, columns: usize| {
            rows + 7 <= inner.height as usize && columns + 2 <= inner.width as usize
        };
        let logo = app
            .pictures
            .size(crate::logo::KEY)
            .filter(|(rows, columns)| fits(*rows, *columns));
        // Leave the moth out on small screens rather than squeeze the text.
        if let Some((rows, columns)) = logo
            && let Some(drawn) = app.pictures.drawn(crate::logo::KEY, inner.width as usize)
        {
            hint.push(Line::default());
            let mut lines = match drawn {
                Drawn::Lines(lines) => lines,
                Drawn::Painted { .. } => {
                    if !app.dialog_open() {
                        app.pictures.place(Placement {
                            x: inner.x + (inner.width - columns as u16) / 2,
                            y: inner.y + 1,
                            columns: columns as u16,
                            rows: rows as u16,
                            key: crate::logo::KEY.to_owned(),
                            selected: false,
                        });
                    }
                    vec![Line::default(); rows]
                }
            };
            for line in &mut lines {
                // Without the indent pictures in messages have.
                if line.spans.first().is_some_and(|span| span.content == "  ") {
                    line.spans.remove(0);
                }
            }
            hint.extend(
                lines
                    .into_iter()
                    .map(|line| line.alignment(Alignment::Center)),
            );
        } else if fits(MOTH.len(), MOTH_WIDTH) {
            hint.push(Line::default());
            hint.extend(
                moth_lines(&theme)
                    .into_iter()
                    .map(|line| line.alignment(Alignment::Center)),
            );
        }
        hint.extend([
            Line::default(),
            Line::from(Span::styled(
                "m o t h r i x",
                Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
            ))
            .alignment(Alignment::Center),
            Line::default(),
            Line::from(Span::styled(
                "Pick a room on the left",
                Style::new().fg(theme.fg),
            ))
            .alignment(Alignment::Center),
            Line::from(Span::styled(
                match app.keymap.short(Act::FindRoom) {
                    Some(key) => format!("click it, or use ↑ ↓ and Enter · {key} to search"),
                    None => "click it, or use ↑ ↓ and Enter".to_owned(),
                },
                Style::new().fg(theme.dim),
            ))
            .alignment(Alignment::Center),
        ]);
        put(frame, Paragraph::new(hint), inner);
        app.viewport.empty(inner.height as usize);
        return;
    }

    // A selected message gets a strip of buttons on the panel's last
    // lines, as many as it needs where the conversation keeps three.
    let bar = if app.selected_item().is_some() && inner.height > 3 {
        bar_height(app, inner.width).min(inner.height as usize - 3) as u16
    } else {
        0
    };
    let view = Rect {
        height: inner.height - bar,
        ..inner
    };

    app.pictures.view_rows = view.height as usize;
    // (The room a picture has in a row: `Layout::of` asks for the same.)
    app.pictures
        .fit_kitty((view.width as usize).saturating_sub(2));
    // The layout of last time, while nothing it was made from changed.
    let made = conversation::Made::of(app, view.width as usize);
    let layout = match app.laid_out.take() {
        Some((from, layout)) if app.keeps_layout && from == made => layout,
        _ => std::rc::Rc::new(conversation::Layout::of(
            &app.state.items,
            &Options::of(app, view.width as usize),
        )),
    };
    app.laid_out = Some((made, std::rc::Rc::clone(&layout)));
    let selected = app
        .selected
        .as_deref()
        .and_then(|selected| layout.rows_of(selected));
    let lines = &layout.rows;
    let total = lines.len();
    let height = view.height as usize;
    let newest = app
        .state
        .items
        .last()
        .map(|item| item.key.clone())
        .unwrap_or_default();
    let shown = app.viewport.laid_out(total, height, &newest, selected);

    if total == 0 {
        put(
            frame,
            Paragraph::new(Span::styled(
                "  Loading messages…",
                Style::new().fg(theme.dim),
            )),
            view,
        );
    } else {
        let (start, end) = (shown.start, shown.end);
        // Short timelines sit at the bottom of the panel, next to the composer.
        let top_padding = height - (end - start);
        let mut text = vec![Line::default(); top_padding];
        for (offset, mut entry) in lines[start..end].iter().cloned().enumerate() {
            let rect = Rect {
                x: view.x,
                y: view.y + (top_padding + offset) as u16,
                width: view.width,
                height: 1,
            };
            let selected = entry.item.is_some() && entry.item == app.selected;
            // The last row of a picture that is in view from its first:
            // it can be painted.
            if let Some((event_id, row, rows, columns)) = entry.picture.take()
                && row + 1 == rows
                && offset + 1 >= rows
                && !app.dialog_open()
            {
                app.pictures.place(Placement {
                    x: view.x + 2,
                    y: rect.y + 1 - rows as u16,
                    columns: columns as u16,
                    rows: rows as u16,
                    key: event_id,
                    selected,
                });
            }
            if let Some(action) = entry.action {
                app.hits.push(Hit { rect, action });
            } else if let Some(event_id) = entry.item {
                app.hits.push(Hit {
                    rect,
                    action: HitAction::Select(event_id),
                });
            }
            for (column, width, action) in entry.spots {
                if column < view.width as usize {
                    let width = width.min(view.width as usize - column) as u16;
                    app.hits.push(Hit {
                        rect: Rect {
                            x: view.x + column as u16,
                            width,
                            ..rect
                        },
                        action,
                    });
                }
            }
            text.push(if selected {
                entry.line.style(Style::new().bg(theme.selection_bg))
            } else {
                entry.line
            });
        }
        put(frame, Paragraph::new(text), view);
    }

    if bar > 0 {
        draw_bar(
            frame,
            app,
            Rect {
                y: inner.bottom() - bar,
                height: bar,
                ..inner
            },
        );
    }

    if !app.viewport.at_bottom() {
        let width = JUMP_LABEL.width() as u16;
        let rect = Rect {
            x: area.right().saturating_sub(width + 1),
            y: area.bottom().saturating_sub(1),
            width,
            height: 1,
        };
        app.hits.push(Hit {
            rect,
            action: HitAction::JumpToBottom,
        });
    }
}

// ---------------------------------------------------------------------------
// Composer
// ---------------------------------------------------------------------------

/// Break the composer text into rows of at most `width` cells and locate the
/// cursor: returns (rows, cursor row, cursor column in cells). Characters
/// drawn as one (graphemes) are laid out as one.
fn composer_layout(text: &str, cursor: usize, width: u16) -> (Vec<String>, usize, u16) {
    use unicode_segmentation::UnicodeSegmentation;
    let width = width.max(1) as usize;
    let mut rows = vec![String::new()];
    let mut used = 0usize;
    let (mut cursor_row, mut cursor_col) = (0usize, 0u16);
    let mut index = 0;
    for grapheme in text.graphemes(true) {
        let chars = grapheme.chars().count();
        let here = (index..index + chars).contains(&cursor);
        index += chars;
        // A line break stays at the end of its row (it is not drawn), so
        // that positions in the rows still add up to positions in the text.
        if grapheme == "\n" || grapheme == "\r\n" {
            if here {
                cursor_row = rows.len() - 1;
                cursor_col = used as u16;
            }
            rows.last_mut()
                .expect("rows is never empty")
                .push_str(grapheme);
            rows.push(String::new());
            used = 0;
            continue;
        }
        let w = grapheme_cells(grapheme);
        if used + w > width {
            rows.push(String::new());
            used = 0;
        }
        if here {
            cursor_row = rows.len() - 1;
            cursor_col = used as u16;
        }
        rows.last_mut()
            .expect("rows is never empty")
            .push_str(grapheme);
        used += w;
    }
    if cursor >= text.chars().count() {
        if used >= width {
            rows.push(String::new());
            used = 0;
        }
        cursor_row = rows.len() - 1;
        cursor_col = used as u16;
    }
    (rows, cursor_row, cursor_col)
}

fn draw_composer(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let focused = app.focus == Focus::Composer;
    let title_color = if focused { theme.accent } else { theme.dim };
    let title_room = (area.width as usize).saturating_sub(
        FORMAT_BUTTON.width()
            + POLL_BUTTON.width()
            + FILE_BUTTON.width()
            + EMOJI_BUTTON.width()
            + 10,
    );
    let (title, cancellable) = match &app.compose {
        Compose::Message
            if app.state.open_thread.as_deref() == Some(crate::matrix::PINNED_VIEW) =>
        {
            (" Pinned messages · Esc goes back ".to_owned(), false)
        }
        Compose::Message if app.state.open_thread.is_some() => {
            (" Reply in thread · Esc leaves it ".to_owned(), false)
        }
        Compose::Message => (" Message ".to_owned(), false),
        Compose::Reply { label, .. } => (
            format!(
                " Reply to {} · Esc cancels ",
                fit(label, title_room.saturating_sub(26))
            ),
            true,
        ),
        Compose::Edit { .. } => (" Edit message · Esc cancels ".to_owned(), true),
    };
    let title = fit(&title, title_room.max(9));
    let title_width = title.width() as u16;
    let mut block = panel(&theme, focused).title(Line::from(Span::styled(
        title,
        Style::new().fg(title_color),
    )));
    let buttons_width = FORMAT_BUTTON.width()
        + EMOJI_BUTTON.width()
        + FILE_BUTTON.width()
        + POLL_BUTTON.width()
        + 3;
    let show_buttons = app.state.open_room.is_some() && area.width as usize > buttons_width + 24;
    if show_buttons {
        block = block.title(
            Line::from(vec![
                Span::styled(FORMAT_BUTTON, Style::new().fg(theme.accent)),
                Span::raw(" "),
                Span::styled(EMOJI_BUTTON, Style::new().fg(theme.accent)),
                Span::raw(" "),
                Span::styled(FILE_BUTTON, Style::new().fg(theme.accent)),
                Span::raw(" "),
                Span::styled(POLL_BUTTON, Style::new().fg(theme.accent)),
            ])
            .alignment(Alignment::Right),
        );
    }
    let inner = block.inner(area);
    put(frame, block, area);
    app.hits.push(Hit {
        rect: area,
        action: HitAction::FocusComposer,
    });
    if cancellable {
        // Clicking the title backs out of the reply/edit.
        app.hits.push(Hit {
            rect: Rect {
                x: area.x + 1,
                y: area.y,
                width: title_width,
                height: 1,
            },
            action: HitAction::CancelCompose,
        });
    }
    if show_buttons {
        let poll_width = POLL_BUTTON.width() as u16;
        let file_width = FILE_BUTTON.width() as u16;
        let poll_x = area.right() - poll_width - 1;
        app.hits.push(Hit {
            rect: Rect {
                x: poll_x,
                y: area.y,
                width: poll_width,
                height: 1,
            },
            action: HitAction::PollTemplate,
        });
        app.hits.push(Hit {
            rect: Rect {
                x: poll_x - 1 - file_width,
                y: area.y,
                width: file_width,
                height: 1,
            },
            action: HitAction::FileTemplate,
        });
        let emoji_width = EMOJI_BUTTON.width() as u16;
        app.hits.push(Hit {
            rect: Rect {
                x: poll_x - 2 - file_width - emoji_width,
                y: area.y,
                width: emoji_width,
                height: 1,
            },
            action: HitAction::OpenEmojiPicker,
        });
        let format_width = FORMAT_BUTTON.width() as u16;
        let format_x = poll_x - 3 - file_width - emoji_width - format_width;
        app.hits.push(Hit {
            rect: Rect {
                x: format_x,
                y: area.y,
                width: format_width,
                height: 1,
            },
            action: HitAction::OpenFormatMenu {
                x: format_x,
                y: area.y,
            },
        });
    }
    if inner.width < 4 || inner.height == 0 {
        return;
    }
    let text_area = Rect {
        x: inner.x + 1,
        width: inner.width - 2,
        ..inner
    };

    app.composer_text_area = text_area;
    app.composer_first_row = 0;
    if app.composer.is_empty() && !focused {
        let hint = if app.state.open_room.is_some() {
            "Write a message…"
        } else {
            "Open a room to write"
        };
        put(
            frame,
            Paragraph::new(Span::styled(hint, Style::new().fg(theme.dim))),
            text_area,
        );
        return;
    }

    let (rows, cursor_row, cursor_col) =
        composer_layout(app.composer.text(), app.composer.cursor(), text_area.width);
    let height = text_area.height as usize;
    // Keep the row with the cursor in view.
    let first = (cursor_row + 1).saturating_sub(height);
    app.composer_text_area = text_area;
    app.composer_first_row = first;

    // Misspelled words get a red underline, grammar findings another colour.
    let normal = Style::new().fg(theme.fg);
    let style_of = |kind: u8| match kind {
        1 => Style::new()
            .fg(theme.error)
            .add_modifier(Modifier::UNDERLINED),
        2 => Style::new()
            .fg(theme.unread)
            .add_modifier(Modifier::UNDERLINED),
        _ => normal,
    };
    let mut misspelled = Marks::new(&app.misspelled());
    let mut grammar = Marks::new(&app.grammar_marks());
    let mut kind_at = |index: usize| {
        // Both are asked, each character in turn (see `Marks`).
        let (misspelled, grammar) = (misspelled.at(index), grammar.at(index));
        match (misspelled, grammar) {
            (true, _) => 1,
            (false, true) => 2,
            (false, false) => 0,
        }
    };
    let mut char_index = 0;
    let mut visible: Vec<Line> = Vec::new();
    for (row_index, row) in rows.iter().enumerate() {
        let mut spans: Vec<Span> = Vec::new();
        let mut run = String::new();
        let mut run_kind = 0u8;
        for c in row.chars() {
            let kind = kind_at(char_index);
            if kind != run_kind && !run.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut run), style_of(run_kind)));
            }
            run_kind = kind;
            if c != '\n' {
                run.push(crate::input::drawn(c));
            }
            char_index += 1;
        }
        if !run.is_empty() {
            spans.push(Span::styled(run, style_of(run_kind)));
        }
        if row_index >= first && visible.len() < height {
            visible.push(Line::from(spans));
        }
    }
    put(frame, Paragraph::new(visible), text_area);
    if focused {
        frame.set_cursor_position((
            text_area.x + cursor_col,
            text_area.y + (cursor_row - first) as u16,
        ));
    }
}

/// The char index in `text` shown at (`row`, `column`) of the message box,
/// for placing the cursor with a click. Clicks past the end of a row land
/// at its end.
pub fn composer_index_at(text: &str, width: u16, row: usize, column: u16) -> usize {
    let (rows, _, _) = composer_layout(text, 0, width);
    let row = row.min(rows.len() - 1);
    let before: usize = rows[..row].iter().map(|line| line.chars().count()).sum();
    let mut used = 0;
    let mut within = 0;
    for grapheme in unicode_segmentation::UnicodeSegmentation::graphemes(rows[row].as_str(), true) {
        let w = grapheme_cells(grapheme);
        if grapheme.starts_with('\n') || grapheme == "\r\n" || used + w > column as usize {
            break;
        }
        used += w;
        within += grapheme.chars().count();
    }
    before + within
}

/// The marked stretches of the message box (char ranges), asked about one
/// character after the other: each mark is looked at once for the whole
/// text, not once per character and frame.
struct Marks {
    /// By where they start.
    marks: Vec<(usize, usize)>,
    /// How many of them start at or before the character asked about last.
    begun: usize,
    /// Where the longest of those ends.
    until: usize,
}

impl Marks {
    fn new(marks: &[(usize, usize)]) -> Self {
        let mut marks = marks.to_vec();
        marks.sort_unstable();
        Self {
            marks,
            begun: 0,
            until: 0,
        }
    }

    /// Whether the character at `index` is in a mark. `index` must not
    /// be smaller than the one asked about before.
    fn at(&mut self, index: usize) -> bool {
        while let Some((start, end)) = self.marks.get(self.begun).copied()
            && start <= index
        {
            self.until = self.until.max(end);
            self.begun += 1;
        }
        index < self.until
    }
}

use mothrix_core::art::{MOTH, MOTH_WIDTH, Part};

/// The moth in the theme's colours: wings in the accent colour, the body
/// plain, eyes and diamonds standing out, moon and stars dim.
fn moth_lines(theme: &Theme) -> Vec<Line<'static>> {
    MOTH.iter()
        .enumerate()
        .map(|(row, text)| {
            let spans: Vec<Span> = text
                .chars()
                .enumerate()
                .map(|(column, c)| {
                    let color = match mothrix_core::art::part(row, column, c) {
                        Part::Eye => theme.unread,
                        Part::Gem => theme.success,
                        Part::Sky => theme.dim,
                        Part::Body => theme.fg,
                        Part::Wing => theme.accent,
                    };
                    Span::styled(c.to_string(), Style::new().fg(color))
                })
                .collect();
            Line::from(spans)
        })
        .collect()
}

/// The @-mention suggestions, floating just above the message box. Where
/// there is no room for all of them, the rows around the selected one;
/// where there is none for a row, nothing, and the popup takes no keys.
fn draw_mentions(frame: &mut Frame, app: &mut App, composer: Rect) {
    app.popup_unseen = false;
    let crate::app::Popup {
        title,
        rows,
        selected,
    } = app.popup();
    if rows.is_empty() {
        return;
    }
    let theme = app.theme;
    let space = composer.y.saturating_sub(frame.area().y);
    let shown = rows.len().min(usize::from(space.saturating_sub(2)));
    let height = rows_for(shown, 2);
    let widest = rows
        .iter()
        .map(|(main, detail)| main.width() + detail.width() + 4)
        .max()
        .unwrap_or(0);
    let width = rows_for(widest, 2)
        .max(rows_for(title.width(), 2))
        .clamp(24, composer.width.saturating_sub(4).max(24));
    // Nor is it drawn over a message box that is not, whose text it
    // completes.
    let composer_shown = composer.height >= 3 && composer.bottom() <= frame.area().bottom();
    if shown == 0 || !composer_shown || composer.width < width + 2 {
        app.popup_unseen = true;
        return;
    }
    // The selected row stays in view.
    let first = selected.unwrap_or(0).saturating_sub(shown - 1);
    let rect = Rect {
        x: composer.x + 2,
        y: composer.y - height,
        width,
        height,
    };
    // Its frame and title take the click too: under them is a message
    // nobody can see.
    app.hits.push(Hit {
        rect,
        action: HitAction::Blocked,
    });
    put(frame, Clear, rect);
    let block = panel(&theme, true).title(Line::from(Span::styled(
        title,
        Style::new().fg(theme.accent),
    )));
    let inner = block.inner(rect);
    put(frame, block, rect);

    for (offset, (index, (main, detail))) in
        rows.iter().enumerate().skip(first).take(shown).enumerate()
    {
        let row = line_at(inner, offset as u16);
        let mut style = Style::new().fg(theme.fg);
        if Some(index) == selected {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let main = fit(main, inner.width as usize - 2);
        let rest = (inner.width as usize).saturating_sub(main.width() + 3);
        let line = Line::from(vec![
            Span::styled(format!(" {main} "), style.add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("{:<rest$}", fit(detail, rest)),
                style.fg(if Some(index) == selected {
                    theme.selection_fg
                } else {
                    theme.dim
                }),
            ),
        ]);
        put(frame, Paragraph::new(line).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::MentionPick(index),
        });
    }
}

/// The device verification dialog, centred over everything else.
fn draw_verify(frame: &mut Frame, app: &mut App, area: Rect, state: VerifyState) {
    let theme = app.theme;
    let text = Style::new().fg(theme.fg);
    let dim = Style::new().fg(theme.dim);

    // The room the dialog can have: its border and the margin taken off.
    let width = 58.min(area.width.saturating_sub(2));
    let inner_height = area.height.saturating_sub(4);
    let body_width = width.saturating_sub(6);
    let mut all_shown = true;

    let mut lines: Vec<Line> = vec![Line::default()];
    let buttons: Vec<(&str, VerifyInput)> = match &state {
        VerifyState::Incoming { device } => {
            lines.push(Line::from(Span::styled(
                format!("{device} asks to verify."),
                text,
            )));
            lines.push(Line::from(Span::styled(
                "Accept to compare emoji on both sides.",
                dim,
            )));
            vec![
                ("Enter Accept", VerifyInput::Accept),
                ("Esc Decline", VerifyInput::Cancel),
            ]
        }
        VerifyState::Waiting => {
            lines.push(Line::from(Span::styled(
                "Waiting for the other side…",
                text,
            )));
            lines.push(Line::from(Span::styled("Accept the request there.", dim)));
            vec![("Esc Cancel", VerifyInput::Cancel)]
        }
        VerifyState::Emojis(emojis) => {
            lines.push(Line::from(Span::styled(
                "Do both devices show these emoji, in this order?",
                text,
            )));
            // One to a line; on a low terminal as many as a line holds.
            // "They match" is offered (and Enter taken, see `unseen`)
            // only when all of them are there to compare, whole.
            let rows = usize::from(inner_height);
            let one_each = verify_emoji_rows(emojis, usize::from(body_width), true);
            let flowed = verify_emoji_rows(emojis, usize::from(body_width), false);
            // With the empty lines around them, or without on the lowest.
            let (shown, spaced) = match (one_each, flowed) {
                (Some(each), _) if each.len() + 5 <= rows => (Some(each), true),
                (_, Some(flowed)) if flowed.len() + 5 <= rows => (Some(flowed), true),
                (_, Some(flowed)) if flowed.len() + 2 <= rows => (Some(flowed), false),
                _ => (None, false),
            };
            match shown {
                Some(shown) => {
                    if spaced {
                        lines.push(Line::default());
                    } else {
                        lines.remove(0);
                    }
                    for row in shown {
                        let mut spans = Vec::new();
                        for (symbol, name) in row {
                            spans.push(Span::raw(format!("   {symbol}  ")));
                            spans.push(Span::styled(name.clone(), text));
                        }
                        lines.push(Line::from(spans));
                    }
                    vec![
                        ("Enter They match", VerifyInput::Confirm),
                        ("Esc They differ", VerifyInput::Cancel),
                    ]
                }
                None => {
                    all_shown = false;
                    lines.remove(0);
                    lines.push(Line::from(Span::styled(
                        "The terminal is too small to show them all:",
                        Style::new().fg(theme.error),
                    )));
                    lines.push(Line::from(Span::styled(
                        "enlarge it to compare.",
                        Style::new().fg(theme.error),
                    )));
                    vec![("Esc Cancel", VerifyInput::Cancel)]
                }
            }
        }
        VerifyState::Confirming => {
            lines.push(Line::from(Span::styled(
                "Waiting for the other device to confirm…",
                text,
            )));
            vec![("Esc Cancel", VerifyInput::Cancel)]
        }
        VerifyState::Done => {
            lines.push(Line::from(Span::styled(
                "✓ This device is verified.",
                Style::new().fg(theme.success).add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(
                "Encrypted history can now be shared with it.",
                dim,
            )));
            vec![("Enter Close", VerifyInput::Cancel)]
        }
        VerifyState::Failed(reason) => {
            lines.push(Line::from(Span::styled(
                "Verification did not complete.",
                Style::new().fg(theme.error).add_modifier(Modifier::BOLD),
            )));
            lines.push(Line::from(Span::styled(reason.clone(), dim)));
            vec![("Enter Close", VerifyInput::Cancel)]
        }
    };
    lines.push(Line::default());

    let height = rows_for(lines.len(), 3).min(area.height.saturating_sub(2));
    if width < 30 || height < 6 {
        return unseen(frame, app, area);
    }
    // Shown, but not all of what is to be compared: nothing to confirm.
    app.overlay_unseen = !all_shown;
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    put(frame, Clear, rect);
    let block = panel(&theme, true).title(Line::from(Span::styled(
        " Verify ",
        Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
    )));
    let inner = block.inner(rect);
    put(frame, block, rect);
    let body = Rect {
        x: inner.x + 2,
        width: inner.width.saturating_sub(4),
        ..inner
    };
    put(frame, Paragraph::new(lines), body);

    let button_row = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..body
    };
    let mut spans = Vec::new();
    let mut column = 0u16;
    for (label, input) in buttons {
        let label = format!(" {label} ");
        let label_width = label.width() as u16;
        app.hits.push(Hit {
            rect: Rect {
                x: button_row.x + column,
                width: label_width,
                ..button_row
            },
            action: HitAction::Verify(input),
        });
        spans.push(Span::styled(
            label,
            Style::new().fg(theme.selection_fg).bg(theme.selection_bg),
        ));
        spans.push(Span::raw("  "));
        column += label_width + 2;
    }
    put(frame, Paragraph::new(Line::from(spans)), button_row);
}

/// The emoji to compare as lines of at most `width` cells: one to a line,
/// or as many as fit. None when one of them does not fit whole.
fn verify_emoji_rows(
    emojis: &[(String, String)],
    width: usize,
    one_each: bool,
) -> Option<Vec<Vec<&(String, String)>>> {
    let mut rows: Vec<Vec<&(String, String)>> = Vec::new();
    let mut used = 0;
    for emoji in emojis {
        // As drawn: three cells, the symbol, two cells, the name.
        let cells = 5 + emoji.0.width() + emoji.1.width();
        if cells > width {
            return None;
        }
        match rows.last_mut() {
            Some(row) if !one_each && used + cells <= width => {
                row.push(emoji);
                used += cells;
            }
            _ => {
                rows.push(vec![emoji]);
                used = cells;
            }
        }
    }
    Some(rows)
}

// ---------------------------------------------------------------------------
// Status bar
// ---------------------------------------------------------------------------

fn draw_status(frame: &mut Frame, app: &mut App, area: Rect) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let account = app.account();
    let (dot, label) = match &account.sync {
        SyncStatus::Online => (
            Span::styled(" ● ", Style::new().fg(theme.success)),
            "online".to_owned(),
        ),
        SyncStatus::Connecting => (Span::styled(" ○ ", dim), "connecting…".to_owned()),
        SyncStatus::Offline => (
            Span::styled(" ● ", Style::new().fg(theme.unread)),
            "offline".to_owned(),
        ),
        SyncStatus::Error(error) => (
            Span::styled(" ✗ ", Style::new().fg(theme.error)),
            format!("sync error: {error}"),
        ),
    };
    let mut left = vec![
        dot,
        Span::styled(label, dim),
        // The name people see, rather than the (possibly very long) id.
        Span::styled(
            format!(
                "  {}",
                match &account.own_name {
                    Some(name) => fit(name, 30),
                    None => crate::app::short_id(&account.user_id, 30),
                }
            ),
            dim,
        ),
    ];
    if account.verified == Some(false) && account.features().encryption {
        left.push(Span::styled(
            "  unverified device · /verify",
            Style::new().fg(theme.unread),
        ));
    }
    // Where nothing else is said: the pass through unread chats that
    // runs, and what is next in it.
    if let Some(notice) = app.notice.clone().or_else(|| app.catch_up_line()) {
        left.push(Span::styled(
            format!("  {notice}"),
            Style::new().fg(theme.unread),
        ));
    }
    let left_width: usize = left.iter().map(|span| span.content.width()).sum();
    put(frame, Paragraph::new(Line::from(left)), area);

    let hints = key_hints(app);
    let hints = hints.as_str();
    let theme_label = match app.keymap.short(Act::Theme) {
        Some(key) => format!("{key} {} ", app.themes.shown().name),
        None => format!("{} ", app.themes.shown().name),
    };
    let search_label = " search ";
    let settings_label = " settings ";
    let buttons_width =
        (search_label.width() + settings_label.width() + theme_label.width()) as u16;
    let right_width = hints.width() as u16 + buttons_width;
    // Keep at least the buttons when space is tight.
    let (hints, right_width) = if (left_width.min(usize::from(u16::MAX)) as u16)
        .saturating_add(right_width)
        .saturating_add(2)
        > area.width
    {
        ("", buttons_width)
    } else {
        (hints, right_width)
    };
    if (left_width.min(usize::from(u16::MAX)) as u16)
        .saturating_add(right_width)
        .saturating_add(2)
        > area.width
    {
        return;
    }
    let rect = Rect {
        x: area.right() - right_width,
        width: right_width,
        ..area
    };
    let button = Style::new().fg(theme.accent);
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(hints, dim),
            Span::styled(search_label, button),
            Span::styled(settings_label, button),
            Span::styled(theme_label.clone(), button),
        ])),
        rect,
    );
    let mut x = area.right() - buttons_width;
    for (label, action) in [
        (search_label, HitAction::OpenSearch),
        (settings_label, HitAction::OpenSettings),
        (theme_label.as_str(), HitAction::NextTheme),
    ] {
        let width = label.width() as u16;
        app.hits.push(Hit {
            rect: Rect { x, width, ..area },
            action,
        });
        x += width;
    }
}

/// A centred dialog box: clears what is underneath, keeps clicks inside
/// it from reaching anything but its own targets, and returns the area
/// inside the border.
fn dialog(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    title: &str,
    width: u16,
    height: u16,
) -> Option<Rect> {
    let theme = app.theme;
    let width = width.min(area.width.saturating_sub(2));
    let height = height.min(area.height.saturating_sub(2));
    if width < 30 || height < 6 {
        unseen(frame, app, area);
        return None;
    }
    let rect = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    app.hits.push(Hit {
        rect,
        action: HitAction::Blocked,
    });
    put(frame, Clear, rect);
    let block = panel(&theme, true).title(Line::from(Span::styled(
        format!(" {title} "),
        Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
    )));
    let inner = block.inner(rect);
    put(frame, block, rect);
    Some(Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    })
}

fn draw_settings(frame: &mut Frame, app: &mut App, area: Rect, settings: &SettingsDialog) {
    let theme = app.theme;
    let rows = Setting::ALL.len() as u16;
    // A note is read whole: it wraps to the dialog's width, and the
    // dialog is as tall as the longest one asks for at that width, so
    // that it keeps its size while the cursor moves.
    let width = 76u16.min(area.width.saturating_sub(2));
    // The frame and its padding take four cells, the note's margins two.
    let note_width = usize::from(width.saturating_sub(6));
    let note_of = |setting: Setting| match setting.note() {
        Some(note) => wrap(note.trim(), note_width),
        None => Vec::new(),
    };
    let tallest = Setting::ALL
        .into_iter()
        .map(|setting| rows_for(note_of(setting).len(), 0))
        .max()
        .unwrap_or(0)
        .max(1);
    let Some(inner) = dialog(frame, app, area, "Settings", width, rows + 6 + tallest) else {
        return;
    };
    let note_lines = note_of(Setting::at(settings.cursor));
    let dim = Style::new().fg(theme.dim);
    let label_width = 26usize;
    let editing = settings.edit.clone();

    // Where there is no room for all of them, the rows around the cursor
    // (a row that is not seen is not changed either), above the note
    // and the help.
    let roomy = inner.height >= rows + 4 + tallest;
    // On a low terminal the note takes the lines it has, as long as one
    // setting and the help stay.
    let note_rows = match roomy {
        true => tallest,
        false => rows_for(note_lines.len(), 0).min(inner.height.saturating_sub(3)),
    };
    let shown = match roomy {
        true => rows,
        false => inner.height.saturating_sub(2 + note_rows).max(1),
    } as usize;
    let first = (settings.cursor + 1).saturating_sub(shown);
    for (index, setting) in Setting::ALL.into_iter().enumerate().skip(first).take(shown) {
        let name = setting.label();
        let row = Rect {
            y: inner.y + 1 + (index - first) as u16,
            height: 1,
            ..inner
        };
        let selected = index == settings.cursor;
        let mut style = Style::new().fg(theme.fg);
        if selected {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let value_width = (row.width as usize).saturating_sub(label_width + 2);
        let typed = editing.as_ref().filter(|_| index == settings.cursor);
        let value = match typed {
            Some(input) => {
                let (shown, column) = input.view(value_width);
                frame.set_cursor_position((row.x + 1 + label_width as u16 + column, row.y));
                shown
            }
            None => fit(&app.setting_value(setting), value_width),
        };
        let value_style = match typed {
            Some(_) => Style::new().fg(theme.fg),
            None => style.fg(theme.accent).add_modifier(Modifier::BOLD),
        };
        let line = Line::from(vec![
            Span::styled(format!(" {name:<label_width$}"), style),
            Span::styled(format!("{value:<value_width$}"), value_style),
        ]);
        put(frame, Paragraph::new(line).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::Setting(setting),
        });
    }

    let note = Rect {
        y: inner.bottom().saturating_sub(1 + note_rows),
        height: note_rows,
        ..inner
    };
    let lines: Vec<Line> = note_lines
        .iter()
        .take(usize::from(note_rows))
        .map(|line| Line::from(format!(" {line}")))
        .collect();
    put(
        frame,
        Paragraph::new(lines).style(Style::new().fg(theme.mention)),
        note,
    );
    let help = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    // A secret's field is empty before anything is typed, so Enter
    // there keeps what is stored, and Delete on the row takes it away.
    let secret = app.setting_is_secret(Setting::at(settings.cursor));
    let text = match (editing.is_some(), secret) {
        (true, true) => " type or paste · Enter save (empty: keep) · Esc cancel",
        (true, false) => " type or paste · Enter save · Esc cancel",
        (false, true) => " ↑↓ choose · Enter to change · Del to clear · Esc close",
        (false, false) => " ↑↓ choose · Enter or click to change · Esc close",
    };
    put(frame, Paragraph::new(Span::styled(text, dim)), help);
    // Which mothrix this is, on the free line under the settings.
    let version = Rect {
        y: inner.bottom().saturating_sub(2 + note_rows),
        height: 1,
        ..inner
    };
    if roomy {
        put(
            frame,
            Paragraph::new(Span::styled(
                format!("mothrix {} · {} ", crate::VERSION, crate::repository()),
                dim,
            ))
            .alignment(Alignment::Right),
            version,
        );
    }
}

/// The height (or width) for `count` entries and `more` beside them. A
/// server says how many people a room has, and a number past what a
/// screen can have is just the most there is.
fn rows_for(count: usize, more: u16) -> u16 {
    u16::try_from(count)
        .unwrap_or(u16::MAX)
        .saturating_add(more)
}

/// `part` of `whole` parts of a side of the screen, however large.
fn share(side: u16, part: u32, whole: u32) -> u16 {
    (u32::from(side) * part / whole) as u16
}

/// A row of clickable buttons, left to right from `x`.
fn draw_buttons(frame: &mut Frame, app: &mut App, row: Rect, buttons: &[(&str, HitAction)]) {
    let theme = app.theme;
    let mut x = row.x + 1;
    for (label, action) in buttons {
        let text = format!(" {label} ");
        let width = (text.width() as u16).min(row.right().saturating_sub(x));
        if width == 0 {
            break;
        }
        let rect = Rect {
            x,
            y: row.y,
            width,
            height: 1,
        };
        put(
            frame,
            Paragraph::new(Span::styled(
                text,
                Style::new().fg(theme.selection_fg).bg(theme.selection_bg),
            )),
            rect,
        );
        app.hits.push(Hit {
            rect,
            action: action.clone(),
        });
        x += width + 1;
    }
}

/// The accounts dialog: who is signed in, and the form for one more.
fn draw_accounts(frame: &mut Frame, app: &mut App, area: Rect, state: AccountsDialog) {
    use crate::app::{ADD_FIELDS, AccountsAction, AccountsMode};

    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);

    if let AccountsMode::Add(form) = &state.mode {
        let Some(inner) = dialog(frame, app, area, "Add an account", 76, 16) else {
            return;
        };
        // Enter signs in with what the fields hold: every one of them is
        // to be seen, above the line of keys.
        if usize::from(inner.height) < ADD_FIELDS.len() + 2 {
            return unseen(frame, app, area);
        }
        let label_width = 11usize;
        for (index, name) in ADD_FIELDS.iter().enumerate() {
            let row = line_at(inner, 1 + index as u16);
            let selected = index == form.field;
            let input = &form.fields[index];
            let value_width = (row.width as usize).saturating_sub(label_width + 2);
            let (shown, column) = if *name == "Password" {
                input.masked().view(value_width)
            } else {
                input.view(value_width)
            };
            if selected && !form.busy {
                frame.set_cursor_position((row.x + 1 + label_width as u16 + column, row.y));
            }
            let label_style = if selected {
                Style::new().fg(theme.accent).add_modifier(Modifier::BOLD)
            } else {
                dim
            };
            let line = Line::from(vec![
                Span::styled(format!(" {name:<label_width$}"), label_style),
                Span::styled(
                    format!("{shown:<value_width$}"),
                    Style::new().fg(theme.fg).bg(theme.selection_bg),
                ),
            ]);
            put(frame, Paragraph::new(line), row);
            app.hits.push(Hit {
                rect: row,
                action: HitAction::Accounts(AccountsAction::Field(index)),
            });
        }
        let hint = match form.field {
            0 => "Like matrix.org, or your full Matrix ID (@you:example.org).",
            1 | 2 => "Empty: sign in through the browser, if the server offers that.",
            _ => "Optional: what the account is called here (school, work …).",
        };
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {hint}"), dim)),
            line_at(inner, 6),
        );
        // What is going on; an address to open can take several lines.
        let status_style = Style::new().fg(if form.failed {
            theme.error
        } else {
            theme.mention
        });
        let width = (inner.width as usize).saturating_sub(2).max(10);
        for (offset, part) in wrap(&form.status, width).into_iter().take(4).enumerate() {
            put(
                frame,
                Paragraph::new(Span::styled(format!(" {part}"), status_style)),
                line_at(inner, 8 + offset as u16),
            );
        }
        let help = line_at(inner, inner.height.saturating_sub(1));
        if form.busy {
            put(
                frame,
                Paragraph::new(Span::styled(
                    " signing in · Esc closes this, the sign-in goes on",
                    dim,
                )),
                help,
            );
        } else {
            draw_buttons(
                frame,
                app,
                help,
                &[
                    (
                        "Enter  sign in",
                        HitAction::Accounts(AccountsAction::Confirm),
                    ),
                    ("Esc  back", HitAction::Accounts(AccountsAction::Back)),
                ],
            );
        }
        return;
    }

    let count = app.state.accounts.len() as u16;
    let Some(inner) = dialog(frame, app, area, "Accounts", 76, count + 8) else {
        return;
    };
    let label_width = 14usize;
    for index in 0..app.state.accounts.len() {
        let row = line_at(inner, 1 + index as u16);
        if row.y + 4 > inner.bottom() {
            break;
        }
        let account = app.state.accounts[index].clone();
        let selected = index == state.cursor;
        let mut style = Style::new().fg(theme.fg);
        if selected {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let (dot, status, color) = match &account.sync {
            SyncStatus::Online => ("●", "online", theme.success),
            SyncStatus::Connecting => ("○", "connecting", theme.dim),
            SyncStatus::Offline => ("●", "offline", theme.unread),
            SyncStatus::Error(_) => ("✗", "error", theme.error),
        };
        // An account in IServ mode has no encryption to trust.
        let trust = match account.verified {
            _ if account.iserv => "IServ",
            Some(true) => "verified",
            Some(false) => "unverified",
            None => "",
        };
        let right = format!("{dot} {status:<10} {trust:<10}");
        let renaming = match &state.mode {
            AccountsMode::Rename(input) if selected => Some(input),
            _ => None,
        };
        let label = match renaming {
            Some(input) => {
                let (shown, column) = input.view(label_width - 1);
                frame.set_cursor_position((row.x + 1 + column, row.y));
                shown
            }
            None => fit(&account.label, label_width - 1),
        };
        let who_width = (row.width as usize).saturating_sub(1 + label_width + right.width() + 1);
        let who = match &account.own_name {
            Some(name) => format!("{name} · {}", account.user_id),
            None => account.user_id.clone(),
        };
        let who = if who.width() > who_width {
            crate::app::short_id(&who, who_width)
        } else {
            who
        };
        let label_style = match renaming {
            Some(_) => Style::new().fg(theme.fg),
            None => style.fg(theme.accent).add_modifier(Modifier::BOLD),
        };
        let line = Line::from(vec![
            Span::styled(" ", style),
            Span::styled(format!("{label:<label_width$}"), label_style),
            Span::styled(format!("{who:<who_width$} "), style),
            Span::styled(right, style.fg(color)),
        ]);
        put(frame, Paragraph::new(line).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::Accounts(AccountsAction::Select(index)),
        });
    }

    let note = line_at(inner, inner.height.saturating_sub(3));
    let buttons = line_at(inner, inner.height.saturating_sub(1));
    match &state.mode {
        AccountsMode::Remove => {
            let account = &app.state.accounts[state.cursor.min(app.state.accounts.len() - 1)];
            let text = format!(
                " Sign out {}? Its data on this computer is deleted, keys included.",
                account.label
            );
            put(
                frame,
                Paragraph::new(Span::styled(text, Style::new().fg(theme.unread))),
                note,
            );
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    ("y  sign out", HitAction::Accounts(AccountsAction::Confirm)),
                    ("n  keep", HitAction::Accounts(AccountsAction::Back)),
                ],
            );
        }
        AccountsMode::Rename(_) => {
            put(
                frame,
                Paragraph::new(Span::styled(
                    " The name is only for you. Empty: back to the profile's name.",
                    dim,
                )),
                note,
            );
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    ("Enter  save", HitAction::Accounts(AccountsAction::Confirm)),
                    ("Esc  cancel", HitAction::Accounts(AccountsAction::Back)),
                ],
            );
        }
        _ => {
            if let SyncStatus::Error(error) = &app.state.accounts[state.cursor].sync {
                put(
                    frame,
                    Paragraph::new(Span::styled(
                        fit(&format!(" {error}"), inner.width as usize),
                        Style::new().fg(theme.error),
                    )),
                    note,
                );
            }
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    ("a  add", HitAction::Accounts(AccountsAction::Add)),
                    ("r  rename", HitAction::Accounts(AccountsAction::Rename)),
                    ("i  IServ", HitAction::Accounts(AccountsAction::Iserv)),
                    ("K  ↑", HitAction::Accounts(AccountsAction::Move(true))),
                    ("J  ↓", HitAction::Accounts(AccountsAction::Move(false))),
                    ("d  sign out", HitAction::Accounts(AccountsAction::Remove)),
                    ("Esc  close", HitAction::Accounts(AccountsAction::Back)),
                ],
            );
        }
    }
}

/// The new recovery key, and the password prompt of an identity reset.
fn draw_recovery(frame: &mut Frame, app: &mut App, area: Rect, key: &str) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    // The key as it wraps inside the dialog (its frame and padding take
    // four cells, the key's margin one).
    let width = 72u16.min(area.width.saturating_sub(2));
    let key_lines = wrap(key, usize::from(width.saturating_sub(5)));
    let height = rows_for(key_lines.len(), 8);
    let Some(inner) = dialog(frame, app, area, "Your recovery key", 72, height) else {
        return;
    };
    // It is shown only now: all of it, or the dialog is not seen.
    if usize::from(inner.height) < key_lines.len() + 5 {
        return unseen(frame, app, area);
    }
    let lines = [
        (
            " Write this down and keep it somewhere safe. It is shown only now.",
            dim,
        ),
        (
            " With it, a new device can read your older encrypted messages.",
            dim,
        ),
    ];
    for (offset, (text, style)) in lines.into_iter().enumerate() {
        put(
            frame,
            Paragraph::new(Span::styled(text, style)),
            line_at(inner, offset as u16 + 1),
        );
    }
    let style = Style::new().fg(theme.accent).add_modifier(Modifier::BOLD);
    for (offset, line) in key_lines.into_iter().enumerate() {
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {line}"), style)),
            line_at(inner, 4 + offset as u16),
        );
    }
    put(
        frame,
        Paragraph::new(Span::styled(" c copy · Esc close (when you have it)", dim)),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The dialog that copies part of a message: its text with the cursor
/// and what is marked, the rows around the cursor where it is long.
fn draw_text_select(frame: &mut Frame, app: &mut App, area: Rect, select: &TextSelect) {
    let theme = app.theme;
    let width = 80u16.min(area.width.saturating_sub(2));
    let text = select.text.text();
    let rows = crate::app::select_text_rows(text, usize::from(width.saturating_sub(4)));
    let height = (rows.len() as u16).saturating_add(4).max(6);
    let Some(inner) = dialog(frame, app, area, "Copy part", width, height) else {
        return;
    };
    let chars: Vec<char> = text.chars().collect();
    let cursor = select.text.cursor();
    let marked = select.marked();
    let cursor_row = rows
        .iter()
        .rposition(|(start, _)| *start <= cursor)
        .unwrap_or(0);
    let visible = usize::from(inner.height.saturating_sub(2)).max(1);
    let first = cursor_row.saturating_sub(visible - 1);
    let mark = Style::new().fg(theme.selection_fg).bg(theme.selection_bg);
    let at_cursor = Style::new().add_modifier(Modifier::REVERSED);
    for (offset, &(start, end)) in rows.iter().enumerate().skip(first).take(visible) {
        // A span for each grapheme, so that an accent or a skin tone stays
        // with the character it goes with (ratatui draws a span's graphemes,
        // and drops one made of a zero-width char alone).
        let row: String = chars[start..end].iter().collect();
        let mut at = start;
        let mut spans: Vec<Span> = Vec::new();
        for grapheme in unicode_segmentation::UnicodeSegmentation::graphemes(row.as_str(), true) {
            let within = at..at + grapheme.chars().count();
            at = within.end;
            let style = if within.contains(&cursor) {
                at_cursor
            } else if marked.is_some_and(|(from, to)| within.start < to && from < within.end) {
                mark
            } else {
                Style::new()
            };
            let shown: String = grapheme.chars().map(crate::input::drawn).collect();
            spans.push(Span::styled(shown, style));
        }
        if offset == cursor_row && cursor == end {
            spans.push(Span::styled(" ", at_cursor));
        }
        put(
            frame,
            Paragraph::new(Line::from(spans)),
            line_at(inner, (offset - first) as u16),
        );
    }
    put(
        frame,
        Paragraph::new(Span::styled(
            fit(
                "Shift+arrows mark (Ctrl: words) · v mark · a all · Enter copy · Esc",
                usize::from(inner.width),
            ),
            Style::new().fg(theme.dim),
        )),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The spelling languages: a box to tick for each, whether its dictionary
/// is there, and for the one under the cursor how to get it.
fn draw_spell_languages(frame: &mut Frame, app: &mut App, area: Rect, list: &SpellLanguages) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let width = 76u16.min(area.width.saturating_sub(2));
    let hint_width = usize::from(width.saturating_sub(6));
    let hint = |at: usize| -> Vec<String> {
        let Some(row) = list.rows.get(at) else {
            return Vec::new();
        };
        let text = if row.installed {
            format!("{}: installed.", row.language)
        } else if row.downloading {
            format!("{}: downloading…", row.language)
        } else {
            format!(
                "{}: not installed; {}.",
                row.language,
                crate::spell::install_hint(&row.language)
            )
        };
        wrap(&text, hint_width)
    };
    // As tall as the longest hint asks for, so it keeps its size.
    let hint_rows = (0..list.rows.len())
        .map(|at| hint(at).len())
        .max()
        .unwrap_or(1) as u16;
    let height = (list.rows.len() as u16).saturating_add(hint_rows + 5);
    let Some(inner) = dialog(frame, app, area, "Spelling languages", width, height) else {
        return;
    };
    let chosen = app.state.prefs.dictionaries();
    let visible = usize::from(inner.height.saturating_sub(hint_rows + 3)).max(1);
    let first = list.cursor.saturating_sub(visible - 1);
    for (offset, (at, row)) in list
        .rows
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let ticked = if chosen.contains(&row.language) {
            "[x]"
        } else {
            "[ ]"
        };
        let name = crate::spell::language_name(&row.language).unwrap_or_default();
        let state = match (row.installed, row.downloading, row.downloadable()) {
            (true, _, _) => "installed",
            (false, true, _) => "downloading…",
            (false, false, true) => "d downloads",
            (false, false, false) => "not installed",
        };
        let text = format!(" {ticked} {:<7} {name:<24} {state}", row.language);
        let style = if at == list.cursor {
            Style::new().fg(theme.selection_fg).bg(theme.selection_bg)
        } else if row.installed {
            Style::new()
        } else {
            dim
        };
        let rect = line_at(inner, offset as u16);
        put(
            frame,
            Paragraph::new(Span::styled(fit(&text, usize::from(inner.width)), style)),
            rect,
        );
        app.hits.push(Hit {
            rect,
            action: HitAction::SpellLanguage(at),
        });
    }
    let below = inner.height.saturating_sub(hint_rows + 2);
    for (offset, line) in hint(list.cursor).into_iter().enumerate() {
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {line}"), dim)),
            line_at(inner, below + offset as u16),
        );
    }
    put(
        frame,
        Paragraph::new(Span::styled(
            fit(
                " Space choose · d download · Esc close",
                usize::from(inner.width),
            ),
            dim,
        )),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The status bar's keys for the part that has them, with the keys they
/// have now; one without a key is left out.
fn key_hints(app: &App) -> String {
    let fixed = |text: &str| Some(text.to_owned());
    let key = |act: Act, what: &str| app.keymap.short(act).map(|key| format!("{key} {what}"));
    let parts = match app.focus {
        Focus::Sidebar => vec![
            fixed("↑↓ Enter open"),
            (app.state.accounts.len() > 1)
                .then(|| key(Act::NextAccount, "account"))
                .flatten(),
            key(Act::UnreadView, "unread"),
            key(Act::Pin, "pin"),
            key(Act::Sort, "sort"),
            key(Act::Fold, "fold"),
            key(Act::Mix, "mix"),
            (app.state.accounts.len() < 2)
                .then(|| key(Act::ToSection, "section"))
                .flatten(),
        ],
        Focus::Timeline => vec![
            fixed("↑↓ select"),
            key(Act::Reply, "reply"),
            key(Act::React, "react"),
            key(Act::Copy, "copy"),
            key(Act::Edit, "edit"),
            key(Act::Delete, "delete"),
        ],
        Focus::Composer => vec![
            fixed("Alt+Enter new line"),
            fixed("↑ select message"),
            key(Act::Search, "search"),
            key(Act::Settings, "settings"),
        ],
        Focus::Panel => vec![
            fixed("↑↓ choose"),
            fixed("m chat"),
            fixed("s settings"),
            key(Act::BorderRight, "width"),
            fixed("Esc back"),
        ],
    };
    let mut hints = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    hints.push_str(" · ");
    hints
}

/// The keys dialog: each key that can be given elsewhere, under the
/// heading of where it works, with the keys it has.
fn draw_keys(frame: &mut Frame, app: &mut App, area: Rect, dialog_state: &KeysDialog) {
    use crate::keys::BINDINGS;
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let height = area.height.saturating_sub(4).max(12);
    let Some(inner) = dialog(frame, app, area, "Keys", 96, height) else {
        return;
    };
    // The lines: a heading where the place changes, then its keys.
    let mut lines: Vec<Option<usize>> = Vec::new();
    let mut place = None;
    for (at, binding) in BINDINGS.iter().enumerate() {
        if place != Some(binding.place) {
            place = Some(binding.place);
            lines.push(None);
        }
        lines.push(Some(at));
    }
    let visible = usize::from(inner.height.saturating_sub(4)).max(1);
    let cursor_line = lines
        .iter()
        .position(|line| *line == Some(dialog_state.cursor))
        .unwrap_or(0);
    let first = cursor_line.saturating_sub(visible - 1);
    let width = usize::from(inner.width);
    for (offset, (index, line)) in lines
        .iter()
        .enumerate()
        .skip(first)
        .take(visible)
        .enumerate()
    {
        let rect = line_at(inner, offset as u16);
        let Some(at) = line else {
            // The heading of the place of the binding below it.
            let heading = lines
                .get(index + 1)
                .copied()
                .flatten()
                .map(|at| BINDINGS[at].place.heading())
                .unwrap_or_default();
            put(
                frame,
                Paragraph::new(Span::styled(
                    heading,
                    Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
                )),
                rect,
            );
            continue;
        };
        let binding = &BINDINGS[*at];
        let selected = *at == dialog_state.cursor;
        let keys = if selected && dialog_state.listening.is_some() {
            "press a key …".to_owned()
        } else {
            match app.keymap.label(binding.act) {
                keys if keys.is_empty() => "(none)".to_owned(),
                keys => keys,
            }
        };
        let own = app.key_config.contains_key(binding.name);
        let text = format!(
            " {:<17}{} {:<22} {}",
            binding.name,
            if own { "*" } else { " " },
            keys,
            binding.does
        );
        let style = if selected {
            Style::new().fg(theme.selection_fg).bg(theme.selection_bg)
        } else {
            Style::new()
        };
        put(
            frame,
            Paragraph::new(Span::styled(fit(&text, width), style)),
            rect,
        );
        app.hits.push(Hit {
            rect,
            action: HitAction::KeyRow(*at),
        });
    }
    let said = match (&dialog_state.listening, &dialog_state.said) {
        (Some(crate::app::Listening::Besides), _) => "The key to add; Esc: none.".to_owned(),
        (Some(_), _) => "The new key; Esc: keep the one it has.".to_owned(),
        (None, Some(said)) => said.clone(),
        (None, None) => "* your own".to_owned(),
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            fit(&format!(" {said}"), width),
            Style::new().fg(theme.unread),
        )),
        line_at(inner, inner.height.saturating_sub(2)),
    );
    put(
        frame,
        Paragraph::new(Span::styled(
            fit(
                " Enter another key · + one more · Backspace none · d built in · Esc close",
                width,
            ),
            dim,
        )),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The password prompt that confirms an identity reset.
fn draw_reset(frame: &mut Frame, app: &mut App, area: Rect, input: &Input) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let Some(inner) = dialog(frame, app, area, "Reset your identity", 72, 12) else {
        return;
    };
    // Enter resets: the warning and the password field are to be seen
    // first, above the line of keys.
    if inner.height < 9 {
        return unseen(frame, app, area);
    }
    let warn = Style::new().fg(theme.unread);
    let lines = [
        (
            " This is the last resort when no other device and no recovery key",
            warn,
        ),
        (
            " is left. Everyone who verified you has to do so again, and encrypted",
            warn,
        ),
        (
            " messages that only the old backup could open stay unreadable.",
            warn,
        ),
        ("", dim),
        (" Your account password confirms it:", dim),
    ];
    for (offset, (text, style)) in lines.into_iter().enumerate() {
        put(
            frame,
            Paragraph::new(Span::styled(text, style)),
            line_at(inner, offset as u16 + 1),
        );
    }
    let (masked, column) = input
        .masked()
        .view((inner.width as usize).saturating_sub(2));
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(" {masked}"),
            Style::new().fg(theme.fg).bg(theme.selection_bg),
        )),
        line_at(inner, 7),
    );
    frame.set_cursor_position((inner.x + 1 + column, inner.y + 7));
    put(
        frame,
        Paragraph::new(Span::styled(" Enter reset · Esc cancel", dim)),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The format menu: each format with its key, over the message box.
fn draw_format_menu(frame: &mut Frame, app: &mut App, area: Rect, menu: crate::app::FormatMenu) {
    use crate::format::Format;
    let theme = app.theme;
    let rows: Vec<(Format, String)> = Format::ALL
        .iter()
        .map(|format| {
            let label = format!(" {}  {:<14}", format.key(), format.label());
            (*format, label)
        })
        .collect();
    let example_width = Format::ALL
        .iter()
        .map(|format| format.example().width())
        .max()
        .unwrap_or(0);
    let width = (rows[0].1.width() + example_width + 3) as u16;
    let height = rows_for(rows.len(), 2);
    if area.width < width || area.height < height {
        return unseen(frame, app, area);
    }
    // Above the button (the message box is at the bottom), else below.
    // (Where the button was when the menu opened: the terminal may have
    // shrunk since, so both ways stay on the screen.)
    let y = if menu.y >= area.y + height {
        menu.y - height
    } else {
        menu.y + 1
    }
    .min(area.bottom() - height);
    let rect = Rect {
        x: menu.x.min(area.right() - width),
        y,
        width,
        height,
    };
    app.hits.push(Hit {
        rect,
        action: HitAction::Blocked,
    });
    put(frame, Clear, rect);
    let block = panel(&theme, true);
    let inner = block.inner(rect);
    put(frame, block, rect);
    for (index, (format, label)) in rows.iter().enumerate() {
        let row = Rect {
            y: inner.y + index as u16,
            height: 1,
            ..inner
        };
        let mut style = Style::new().fg(theme.fg);
        if index == menu.cursor {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let line = Line::from(vec![
            Span::styled(label.clone(), style),
            Span::styled(
                format!("{:<example_width$} ", format.example()),
                style.fg(theme.dim),
            ),
        ]);
        put(frame, Paragraph::new(line).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::FormatPick(*format),
        });
    }
}

/// The help: every key and command, narrowed by what is typed.
fn draw_help(frame: &mut Frame, app: &mut App, area: Rect, help: crate::app::Help) {
    let theme = app.theme;
    let lines = app.help_shown();
    let Some(inner) = dialog(frame, app, area, "Help", 92, area.height.saturating_sub(2)) else {
        return;
    };
    let (query, column) = help.filter.view((inner.width as usize).saturating_sub(3));
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(" / ", Style::new().fg(theme.accent)),
            Span::styled(query, Style::new().fg(theme.fg)),
        ])),
        Rect { height: 1, ..inner },
    );
    frame.set_cursor_position((inner.x + 3 + column, inner.y));

    // Between the filter line and the line of keys at the bottom.
    let rows = inner.height.saturating_sub(3) as usize;
    let first = help.scroll.min(lines.len().saturating_sub(rows));
    if let Some(state) = app.overlays.get_mut::<crate::app::Help>() {
        state.scroll = first;
    }
    let keys_width = 24usize;
    let text_width = (inner.width as usize).saturating_sub(keys_width + 3);
    for (offset, line) in lines.iter().skip(first).take(rows).enumerate() {
        let row = Rect {
            y: inner.y + 2 + offset as u16,
            height: 1,
            ..inner
        };
        let line = match line {
            crate::app::HelpLine::Section(title) => Line::from(Span::styled(
                format!(" {title}"),
                Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
            )),
            crate::app::HelpLine::Entry { keys, what } => Line::from(vec![
                Span::styled(
                    format!("   {:<keys_width$}", fit(keys, keys_width)),
                    Style::new().fg(theme.mention),
                ),
                Span::styled(fit(what, text_width), Style::new().fg(theme.fg)),
            ]),
        };
        put(frame, Paragraph::new(line), row);
    }
    let more = if lines.len() > rows {
        format!(
            " · {}-{} of {}",
            first + 1,
            (first + rows).min(lines.len()),
            lines.len()
        )
    } else {
        String::new()
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(" type to narrow · ↑↓ PgUp PgDn scroll · Esc close{more}"),
            Style::new().fg(theme.dim),
        )),
        Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        },
    );
}

/// The dialog for choosing the room a message is forwarded to.
fn draw_forward(frame: &mut Frame, app: &mut App, area: Rect, forward: Forward) {
    let theme = app.theme;
    // With several accounts, whose each room is.
    let several = app.state.accounts.len() > 1;
    let targets: Vec<(String, bool, RoomKey)> = app
        .forward_targets()
        .iter()
        .map(|room| {
            let name = match app.state.accounts.get(room.account).filter(|_| several) {
                Some(account) => format!("{} · {}", room.name, account.label),
                None => room.name.clone(),
            };
            (name, room.is_dm, room.id.clone())
        })
        .collect();
    let height = rows_for(targets.len(), 6)
        .min(area.height.saturating_sub(2))
        .max(8);
    let Some(inner) = dialog(frame, app, area, "Forward to", 56, height) else {
        return;
    };
    let (query, column) = forward
        .filter
        .view((inner.width as usize).saturating_sub(3));
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(" / ", Style::new().fg(theme.accent)),
            Span::styled(query, Style::new().fg(theme.fg)),
        ])),
        Rect { height: 1, ..inner },
    );
    frame.set_cursor_position((inner.x + 3 + column, inner.y));

    let rows = inner.height.saturating_sub(4) as usize;
    // Enter forwards to the room under the cursor: not to one of a list
    // without a line.
    if rows == 0 && !targets.is_empty() {
        unseen(frame, app, area);
    }
    let cursor = app.forward_cursor();
    let first = cursor.unwrap_or(0).saturating_sub(rows.saturating_sub(1));
    for (offset, (index, (name, is_dm, key))) in targets
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .enumerate()
    {
        let row = Rect {
            y: inner.y + 2 + offset as u16,
            height: 1,
            ..inner
        };
        let mut style = Style::new().fg(theme.fg);
        if Some(index) == cursor {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let icon = if *is_dm { "@" } else { "#" };
        let text = format!(
            " {icon} {}",
            fit(name, (row.width as usize).saturating_sub(4))
        );
        put(
            frame,
            Paragraph::new(Span::styled(text, style)).style(style),
            row,
        );
        app.hits.push(Hit {
            rect: row,
            action: HitAction::ForwardTo(key.clone()),
        });
    }
    if targets.is_empty() {
        put(
            frame,
            Paragraph::new(Span::styled(
                " No room by that name",
                Style::new().fg(theme.dim),
            )),
            Rect {
                y: inner.y + 2,
                height: 1,
                ..inner
            },
        );
    }
    put(
        frame,
        Paragraph::new(Span::styled(
            " type to narrow · ↑↓ choose · Enter forward · Esc cancel",
            Style::new().fg(theme.dim),
        )),
        Rect {
            y: inner.bottom() - 1,
            height: 1,
            ..inner
        },
    );
}

/// The drafts dialog: where something was written and not sent, and,
/// once asked for (`t`), what.
fn draw_drafts(frame: &mut Frame, app: &mut App, area: Rect, drafts: &crate::app::DraftsDialog) {
    let theme = app.theme;
    let rows = app.state.draft_rows();
    let height = rows_for(rows.len(), 5)
        .min(area.height.saturating_sub(2))
        .max(8);
    let Some(inner) = dialog(frame, app, area, "Drafts", 64, height) else {
        return;
    };
    let shown = inner.height.saturating_sub(3) as usize;
    // Enter opens the draft under the cursor: not one of a list without
    // a line.
    if shown == 0 && !rows.is_empty() {
        unseen(frame, app, area);
    }
    let cursor = app.drafts_cursor();
    let first = cursor.unwrap_or(0).saturating_sub(shown.saturating_sub(1));
    let width = (inner.width as usize).saturating_sub(4);
    for (offset, (index, draft)) in rows.iter().enumerate().skip(first).take(shown).enumerate() {
        let row = line_at(inner, 1 + offset as u16);
        let on = Some(index) == cursor;
        let style = match on {
            true => Style::new().bg(theme.selection_bg).fg(theme.selection_fg),
            false => Style::new().fg(theme.fg),
        };
        // Beside the name, in a dimmer colour: whose room, and where in it.
        let beside = match on {
            true => style,
            false => Style::new().fg(theme.dim),
        };
        let mut place = String::new();
        for part in [&draft.account, &draft.place] {
            if !part.is_empty() {
                place.push_str(" · ");
                place.push_str(part);
            }
        }
        let icon = if draft.is_dm { "@" } else { "#" };
        let name = fit(&draft.room_name, width.saturating_sub(place.width()).max(8));
        let mut spans = vec![
            Span::styled(format!(" {icon} {name}"), style),
            Span::styled(place.clone(), beside),
        ];
        if drafts.texts {
            let used = name.width() + place.width() + 2;
            let text = fit(draft.text.trim(), width.saturating_sub(used));
            if !text.is_empty() {
                spans.push(Span::styled(format!("  {text}"), beside));
            }
        }
        put(frame, Paragraph::new(Line::from(spans)).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::OpenDraft(crate::model::Conversation::new(
                draft.room.clone(),
                draft.thread.clone(),
            )),
        });
    }
    if rows.is_empty() {
        put(
            frame,
            Paragraph::new(Span::styled(
                " No unfinished drafts",
                Style::new().fg(theme.dim),
            )),
            line_at(inner, 1),
        );
    }
    let texts = match drafts.texts {
        true => "t hide what is written",
        false => "t show what is written",
    };
    let hint = format!(" ↑↓ choose · Enter open · {texts} · Esc close");
    let foot = line_at(inner, inner.height.saturating_sub(1));
    put(
        frame,
        Paragraph::new(Span::styled(hint.clone(), Style::new().fg(theme.dim))),
        foot,
    );
    // The words about the texts can be clicked.
    if let Some(at) = hint.find(texts) {
        app.hits.push(Hit {
            rect: Rect {
                x: foot.x.saturating_add(hint[..at].width() as u16),
                width: (texts.width() as u16).min(foot.width),
                ..foot
            }
            .intersection(foot),
            action: HitAction::DraftTexts,
        });
    }
}

/// The reminders dialog: the messages to come back to, each with its
/// room (and account), whether it was in a thread and when it is due,
/// the due ones first; or, while one is asked for, the times offered.
fn draw_reminders(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    reminders: &crate::app::RemindersDialog,
) {
    let theme = app.theme;
    if let Some(choosing) = &reminders.choosing {
        // The times offered, "Another time…" under them, and while a
        // time is typed there three lines for what core reads it as.
        let count = choosing.choices.len() + 1;
        let said: u16 = if choosing.typing.is_some() { 3 } else { 0 };
        let height = rows_for(count, 5 + said).min(area.height.saturating_sub(2));
        let title = match choosing.alone {
            true => "Remind me",
            false => "Remind me at another time",
        };
        let Some(inner) = dialog(frame, app, area, title, 60, height) else {
            return;
        };
        // Enter takes the time under the cursor, or the one typed as
        // the line under it says: all of that is to be seen first.
        if (inner.height as usize) < count + 3 + said as usize {
            unseen(frame, app, area);
        }
        for (index, choice) in choosing.choices.iter().enumerate() {
            let row = line_at(inner, 1 + index as u16);
            let on = index == choosing.cursor;
            let style = match on {
                true => Style::new().bg(theme.selection_bg).fg(theme.selection_fg),
                false => Style::new().fg(theme.fg),
            };
            let beside = match on {
                true => style,
                false => Style::new().fg(theme.dim),
            };
            let spans = vec![
                Span::styled(format!(" {} {}", index + 1, choice.label), style),
                Span::styled(format!("  {}", choice.when), beside),
            ];
            put(frame, Paragraph::new(Line::from(spans)).style(style), row);
            app.hits.push(Hit {
                rect: row,
                action: HitAction::ReminderTime(index),
            });
        }
        let other = choosing.choices.len();
        let row = line_at(inner, 1 + other as u16);
        let foot = line_at(inner, inner.height.saturating_sub(1));
        let Some(typing) = &choosing.typing else {
            let style = match other == choosing.cursor {
                true => Style::new().bg(theme.selection_bg).fg(theme.selection_fg),
                false => Style::new().fg(theme.fg),
            };
            put(
                frame,
                Paragraph::new(Span::styled(format!(" {} Another time…", other + 1), style))
                    .style(style),
                row,
            );
            app.hits.push(Hit {
                rect: row,
                action: HitAction::ReminderTime(other),
            });
            put(
                frame,
                Paragraph::new(Span::styled(
                    " ↑↓ choose · Enter take · Esc back",
                    Style::new().fg(theme.dim),
                )),
                foot,
            );
            return;
        };
        let label = format!(" {} When: ", other + 1);
        let before = label.width() as u16;
        let (shown, column) = typing.view((row.width as usize).saturating_sub(label.width() + 1));
        if row.height > 0 && !app.overlay_unseen {
            frame.set_cursor_position((row.x + before + column, row.y));
        }
        put(
            frame,
            Paragraph::new(Line::from(vec![
                Span::styled(label, Style::new().fg(theme.accent)),
                Span::styled(shown, Style::new().fg(theme.fg)),
            ])),
            row,
        );
        // What core reads it as, in its words, or why it reads no time:
        // under the line, where it is typed.
        let (words, style) = match app.reminder_typed() {
            _ if typing.is_empty() && !choosing.refused => (
                crate::reminders::TYPED_HINT.to_owned(),
                Style::new().fg(theme.dim),
            ),
            Some(Ok(typed)) => (typed.when, Style::new().fg(theme.accent)),
            Some(Err(why)) if choosing.refused => (why, Style::new().fg(theme.error)),
            Some(Err(why)) => (why, Style::new().fg(theme.dim)),
            None => (String::new(), Style::new()),
        };
        let under = Rect {
            x: row.x.saturating_add(before),
            y: row.y.saturating_add(1),
            width: row.width.saturating_sub(before + 1),
            height: said,
        }
        .intersection(Rect {
            height: inner.height.saturating_sub(2),
            ..inner
        });
        put(
            frame,
            Paragraph::new(Span::styled(words, style)).wrap(ratatui::widgets::Wrap { trim: true }),
            under,
        );
        put(
            frame,
            Paragraph::new(Span::styled(
                " Enter take · Esc back to the times",
                Style::new().fg(theme.dim),
            )),
            foot,
        );
        return;
    }
    let rows = app.reminder_rows();
    let height = rows_for(rows.len(), 5)
        .min(area.height.saturating_sub(2))
        .max(8);
    let Some(inner) = dialog(frame, app, area, "Reminders", 72, height) else {
        return;
    };
    let shown = inner.height.saturating_sub(3) as usize;
    // The keys are for the reminder under the cursor: not one of a list
    // without a line.
    if shown == 0 && !rows.is_empty() {
        unseen(frame, app, area);
    }
    let cursor = app.reminders_cursor();
    let first = cursor.unwrap_or(0).saturating_sub(shown.saturating_sub(1));
    let width = (inner.width as usize).saturating_sub(4);
    for (offset, (index, reminder)) in rows.iter().enumerate().skip(first).take(shown).enumerate() {
        let row = line_at(inner, 1 + offset as u16);
        let on = Some(index) == cursor;
        let style = match on {
            true => Style::new().bg(theme.selection_bg).fg(theme.selection_fg),
            false => Style::new().fg(theme.fg),
        };
        let beside = match on {
            true => style,
            false => Style::new().fg(theme.dim),
        };
        // When it is due stands out once its time has come.
        let when = match (on, reminder.due) {
            (true, _) => style,
            (false, true) => Style::new().fg(theme.unread),
            (false, false) => Style::new().fg(theme.dim),
        };
        // Whose room, where in it, and why it cannot be gone to.
        let mut place = String::new();
        for part in [&reminder.account, &reminder.place, &reminder.gone] {
            if !part.is_empty() {
                place.push_str(" · ");
                place.push_str(part);
            }
        }
        let icon = if reminder.is_dm { "@" } else { "#" };
        // A room that is not listed has no name to show.
        let named = match reminder.room_name.is_empty() {
            true => "a chat",
            false => reminder.room_name.as_str(),
        };
        let due = format!("  {}", reminder.when);
        let name = fit(
            named,
            width.saturating_sub(place.width() + due.width()).max(8),
        );
        let mut spans = vec![
            Span::styled(format!(" {icon} {name}"), style),
            Span::styled(place.clone(), beside),
            Span::styled(due.clone(), when),
        ];
        // The message's words, where it happens to be loaded.
        let used = name.width() + place.width() + due.width() + 2;
        let text = fit(&reminder.text, width.saturating_sub(used));
        if !text.is_empty() {
            spans.push(Span::styled(format!("  {text}"), beside));
        }
        put(frame, Paragraph::new(Line::from(spans)).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::Reminder {
                room: reminder.room.clone(),
                event_id: reminder.event_id.clone(),
            },
        });
    }
    if rows.is_empty() {
        put(
            frame,
            Paragraph::new(Span::styled(" No reminders", Style::new().fg(theme.dim))),
            line_at(inner, 1),
        );
    }
    let (dismiss, again) = ("d dismiss", "r another time");
    let hint = format!(" ↑↓ choose · Enter open · {dismiss} · {again} · Esc close");
    let foot = line_at(inner, inner.height.saturating_sub(1));
    put(
        frame,
        Paragraph::new(Span::styled(hint.clone(), Style::new().fg(theme.dim))),
        foot,
    );
    // The words for the reminder under the cursor can be clicked.
    for (words, action) in [
        (dismiss, HitAction::DismissReminder),
        (again, HitAction::RescheduleReminder),
    ] {
        if let Some(at) = hint.find(words) {
            app.hits.push(Hit {
                rect: Rect {
                    x: foot.x.saturating_add(hint[..at].width() as u16),
                    width: (words.width() as u16).min(foot.width),
                    ..foot
                }
                .intersection(foot),
                action,
            });
        }
    }
}

/// The polls dialog: the open polls that wait for a vote, each with its
/// room (and account) and its question, and under them core's line
/// about what the list is of ([`crate::open_polls::SCOPE`]).
fn draw_polls(frame: &mut Frame, app: &mut App, area: Rect, polls: &crate::app::PollsDialog) {
    use crate::open_polls::{LOOKING, NONE, SCOPE};
    let theme = app.theme;
    let width = 76u16.min(area.width.saturating_sub(2));
    // The frame and its padding take four cells, the lines' margins two.
    let scope = wrap(SCOPE, usize::from(width.saturating_sub(6)));
    let listed = polls.polls.len().max(1);
    let height = rows_for(listed, scope.len() as u16 + 5)
        .min(area.height.saturating_sub(2))
        .max(8);
    let Some(inner) = dialog(frame, app, area, "Open polls", width, height) else {
        return;
    };
    // Under the list: an empty line, the scope and the keys. A low
    // terminal shows less of the scope before it shows no poll.
    let scope_rows = (scope.len() as u16).min(inner.height.saturating_sub(4));
    let shown = inner.height.saturating_sub(scope_rows + 3) as usize;
    // Enter opens the poll under the cursor: not one of a list without
    // a line.
    if shown == 0 && !polls.polls.is_empty() {
        unseen(frame, app, area);
    }
    let cursor = polls.cursor();
    let first = cursor.saturating_sub(shown.saturating_sub(1));
    let room = (inner.width as usize).saturating_sub(4);
    for (offset, (index, poll)) in polls
        .polls
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
        .enumerate()
    {
        let row = line_at(inner, 1 + offset as u16);
        let on = index == cursor;
        let style = match on {
            true => Style::new().bg(theme.selection_bg).fg(theme.selection_fg),
            false => Style::new().fg(theme.fg),
        };
        // The room, and whose it is, in a dimmer colour before the
        // question; no more than two fifths of the line.
        let beside = match on {
            true => style,
            false => Style::new().fg(theme.dim),
        };
        let mut place = fit(&poll.room_name, (room * 2 / 5).max(8));
        if !poll.account.is_empty() {
            place.push_str(" · ");
            place.push_str(&fit(&poll.account, 16));
        }
        let question = fit(&poll.question, room.saturating_sub(place.width() + 2));
        let spans = vec![
            Span::styled(format!(" {place}  "), beside),
            Span::styled(question, style),
        ];
        put(frame, Paragraph::new(Line::from(spans)).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::OpenPoll {
                room: poll.room.clone(),
                event_id: poll.event_id.clone(),
            },
        });
    }
    if polls.polls.is_empty() {
        let words = match polls.waiting {
            true => LOOKING,
            false => NONE,
        };
        put(
            frame,
            Paragraph::new(Span::styled(
                format!(" {}", fit(words, room)),
                Style::new().fg(theme.dim),
            )),
            line_at(inner, 1),
        );
    }
    let foot = inner.height.saturating_sub(1);
    for (offset, words) in scope.iter().take(scope_rows as usize).enumerate() {
        put(
            frame,
            Paragraph::new(Span::styled(
                format!(" {words}"),
                Style::new().fg(theme.dim),
            )),
            line_at(inner, foot.saturating_sub(scope_rows) + offset as u16),
        );
    }
    let more = match polls.waiting && !polls.polls.is_empty() {
        true => " · still looking…",
        false => "",
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(" ↑↓ choose · Enter open · Esc close{more}"),
            Style::new().fg(theme.dim),
        )),
        line_at(inner, foot),
    );
}

/// The room info dialog: what the room is and who is in it.
fn draw_room_info(frame: &mut Frame, app: &mut App, area: Rect, info: RoomInfo) {
    let members = info.details.as_ref().map_or(0, |d| d.members.len());
    let height = rows_for(members, 11)
        .min(area.height.saturating_sub(2))
        .max(12);
    let Some(inner) = dialog(frame, app, area, "Room", 76, height) else {
        return;
    };
    // Its keys and buttons are about the person under the cursor:
    // where none is listed, nobody sees who that is.
    let hits = app.hits.len();
    if !room_info_content(frame, app, inner, &info) {
        app.hits.truncate(hits);
        unseen(frame, app, area);
    }
}

/// The room info beside the conversation: the room's info and people, or
/// its settings, in a panel of its own.
fn draw_info_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    let Some(panel) = app.panel.clone() else {
        return;
    };
    let theme = app.theme;
    let title = if panel.settings.is_some() {
        " Room settings "
    } else {
        " Room "
    };
    let block =
        crate::ui::panel(&theme, app.focus == Focus::Panel).title(Line::from(Span::styled(
            title,
            Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
        )));
    let inner = block.inner(area);
    put(frame, block, area);
    app.hits.push(Hit {
        rect: area,
        action: HitAction::FocusPanel,
    });
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2),
        ..inner
    };
    // (No dialog, so nothing is said over it: with the people, or the
    // setting under the cursor, out of sight, `on_panel_key` takes only
    // Esc and says why, and no button is there to be clicked.)
    let hits = app.hits.len();
    app.panel_unseen = match &panel.settings {
        Some(settings) => !room_settings_content(frame, app, inner, settings, 3),
        None => !room_info_content(frame, app, inner, &panel.info),
    };
    if app.panel_unseen {
        app.hits.truncate(hits);
    }
    // Its left edge can be dragged.
    app.hits.push(Hit {
        rect: Rect { width: 1, ..area },
        action: HitAction::Border(crate::app::Border::Panel),
    });
}

/// Buttons in rows of `width`, as many in a row as fit.
fn button_rows<'a>(width: u16, buttons: &[(&'a str, HitAction)]) -> Vec<Vec<(&'a str, HitAction)>> {
    let mut rows: Vec<Vec<(&str, HitAction)>> = Vec::new();
    let mut x = 1;
    for (label, action) in buttons {
        let wide = label.width() as u16 + 2;
        match rows.last_mut() {
            Some(row) if x + wide <= width => row.push((label, action.clone())),
            _ => {
                rows.push(vec![(label, action.clone())]);
                x = 1;
            }
        }
        x += wide + 1;
    }
    rows
}

/// What the room info shows, inside `inner`: the dialog's or the panel's.
/// False where it is too low to list any of the room's people while its
/// keys are about the one under the cursor (nothing is asked or typed):
/// then they must not be taken.
fn room_info_content(frame: &mut Frame, app: &mut App, inner: Rect, info: &RoomInfo) -> bool {
    use crate::app::{InfoAction, InfoConfirm, InfoInput, InfoMode};

    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let line_at = |offset: u16| line_at(inner, offset);
    let Some(details) = &info.details else {
        put(
            frame,
            Paragraph::new(Span::styled(" Loading…", dim)),
            line_at(1),
        );
        return true;
    };
    let width = inner.width as usize;

    let lock = if details.encrypted {
        Span::styled("  encrypted", Style::new().fg(theme.success))
    } else {
        Span::styled("  not encrypted", dim)
    };
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!(" {}", fit(&details.name, width.saturating_sub(18))),
                Style::new().fg(theme.fg).add_modifier(Modifier::BOLD),
            ),
            lock,
        ])),
        line_at(0),
    );
    let address = if details.alias.is_empty() {
        details.room.as_str()
    } else {
        &details.alias
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(
                " {}",
                crate::app::short_id(address, width.saturating_sub(2))
            ),
            dim,
        )),
        line_at(1),
    );
    let topic = details.topic.lines().next().unwrap_or_default().trim();
    let topic = if topic.is_empty() { "no topic" } else { topic };
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(" {}", fit(topic, width.saturating_sub(2))),
            Style::new().fg(theme.fg),
        )),
        line_at(2),
    );
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(
                " People ({})",
                details
                    .members
                    .iter()
                    .filter(|member| !member.banned)
                    .count()
            ),
            dim.add_modifier(Modifier::BOLD),
        )),
        line_at(4),
    );

    // What concerns the person under the cursor, then the room: the
    // buttons below, on as many rows as they take.
    // What core's rule offers for them (`member::offered`).
    let own = app.own_user_in(&info.room);
    let can = info
        .selected()
        .map(|member| {
            let features = app.state.room_features(&info.room);
            crate::member::offered(details, member, &own, features)
        })
        .unwrap_or_default();
    let mut person: Vec<(&str, HitAction)> = Vec::new();
    if can.message {
        person.push(("m  chat", HitAction::RoomInfo(InfoAction::Message)));
    }
    if can.verify {
        person.push(("v  verify", HitAction::RoomInfo(InfoAction::Verify)));
    }
    if details.can_invite {
        person.push(("i  invite", HitAction::RoomInfo(InfoAction::Invite)));
    }
    if can.let_back {
        person.push(("u  let back", HitAction::RoomInfo(InfoAction::Unban)));
    }
    if can.remove {
        person.push(("x  remove", HitAction::RoomInfo(InfoAction::Kick)));
    }
    if can.ban {
        person.push(("b  ban", HitAction::RoomInfo(InfoAction::Ban)));
    }
    if can.role {
        person.push(("r  role", HitAction::RoomInfo(InfoAction::Role)));
    }
    let mut room: Vec<(&str, HitAction)> = Vec::new();
    if details.can_rename {
        room.push(("n  name", HitAction::RoomInfo(InfoAction::Rename)));
    }
    if details.can_set_topic {
        room.push(("t  topic", HitAction::RoomInfo(InfoAction::Topic)));
    }
    room.push(("s  settings", HitAction::RoomInfo(InfoAction::Settings)));
    room.push(("L  leave", HitAction::RoomInfo(InfoAction::Leave)));
    let person = button_rows(inner.width, &person);
    let room = button_rows(inner.width, &room);
    let button_lines = (person.len() + room.len()) as u16;
    // A blank line, a line for what is asked, the buttons.
    let below = button_lines + 2;

    // The list scrolls to keep the cursor in view.
    let rows = inner.height.saturating_sub(5 + below) as usize;
    let people_seen =
        rows > 0 || details.members.is_empty() || !matches!(info.mode, InfoMode::List);
    let first = info.cursor.saturating_sub(rows.saturating_sub(1));
    for (offset, (index, member)) in details
        .members
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .enumerate()
    {
        let row = line_at(5 + offset as u16);
        let selected = index == info.cursor;
        let mut style = Style::new().fg(theme.fg);
        if selected {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let role = details.settings.listed_role(member.level);
        let tag = match (member.banned, member.invited, role.is_empty()) {
            (true, _, _) => "banned".to_owned(),
            (_, true, true) => "invited".to_owned(),
            (_, true, false) => format!("{role}, invited"),
            _ => role,
        };
        let tag = tag.as_str();
        let name_width = 24.min(width / 3);
        let id_width = width.saturating_sub(name_width + tag.width() + 4);
        let line = Line::from(vec![
            Span::styled(
                format!(" {:<name_width$} ", fit(&member.name, name_width)),
                style,
            ),
            Span::styled(
                format!(
                    "{:<id_width$} ",
                    crate::app::short_id(&member.user_id, id_width)
                ),
                style.fg(if selected {
                    theme.selection_fg
                } else {
                    theme.dim
                }),
            ),
            Span::styled(tag.to_owned(), style.fg(theme.accent)),
        ]);
        put(frame, Paragraph::new(line).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::RoomInfo(InfoAction::Select(index)),
        });
    }

    let note_y = inner.height.saturating_sub(below - 1);
    let note = line_at(note_y);
    let buttons = line_at(inner.height.saturating_sub(1));
    let who = info
        .selected()
        .map(|member| member.name.clone())
        .unwrap_or_default();
    match &info.mode {
        InfoMode::Input(what, input) => {
            let label = match what {
                InfoInput::Invite => " Invite (@name:server): ".to_owned(),
                InfoInput::Name => " Room name: ".to_owned(),
                // Its other lines are not in the field: they stay.
                InfoInput::Topic => match details.topic.lines().count() {
                    0 | 1 => " Topic: ".to_owned(),
                    count => format!(" Topic (line 1 of {count}, empty: no topic): "),
                },
            };
            let (shown, column) = input.view(width.saturating_sub(label.width() + 1));
            frame.set_cursor_position((note.x + label.width() as u16 + column, note.y));
            put(
                frame,
                Paragraph::new(Line::from(vec![
                    Span::styled(label, Style::new().fg(theme.accent)),
                    Span::styled(shown, Style::new().fg(theme.fg)),
                ])),
                note,
            );
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    ("Enter  ok", HitAction::RoomInfo(InfoAction::Confirm)),
                    ("Esc  cancel", HitAction::RoomInfo(InfoAction::Back)),
                ],
            );
        }
        InfoMode::Confirm(what) => {
            // About a member: core's question (`member::question`).
            let asked = |act| {
                crate::member::question(act, &who).map(|question| {
                    let detail = question.detail.map(|detail| format!(" {detail}"));
                    (
                        format!(" {}{}", question.title, detail.unwrap_or_default()),
                        format!("y  {}", question.yes.to_lowercase()),
                    )
                })
            };
            let (question, yes) = match what {
                InfoConfirm::Kick => asked(crate::member::Act::Remove),
                InfoConfirm::Ban => asked(crate::member::Act::Ban),
                InfoConfirm::Leave => Some((
                    format!(
                        " Leave {}? You need an invitation to return to a private room.",
                        details.name
                    ),
                    "y  leave".to_owned(),
                )),
            }
            .unwrap_or_default();
            // On as many lines as there are above the buttons.
            let room = usize::from(inner.height.saturating_sub(1 + note_y)).max(1);
            for (offset, line) in wrap(&question, width).into_iter().take(room).enumerate() {
                put(
                    frame,
                    Paragraph::new(Span::styled(line, Style::new().fg(theme.unread))),
                    line_at(note_y + offset as u16),
                );
            }
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    (yes.as_str(), HitAction::RoomInfo(InfoAction::Confirm)),
                    ("n  no", HitAction::RoomInfo(InfoAction::Back)),
                ],
            );
        }
        InfoMode::Role(level) => {
            let role = details.settings.role_name(*level);
            put(
                frame,
                Paragraph::new(Line::from(vec![
                    Span::styled(format!(" Role of {who}: "), Style::new().fg(theme.accent)),
                    Span::styled(
                        format!("◂ {role} ▸"),
                        Style::new().fg(theme.fg).add_modifier(Modifier::BOLD),
                    ),
                ])),
                note,
            );
            let me = app.own_user_in(&info.room);
            let own = info.selected().is_some_and(|member| member.user_id == me);
            if let Some(why) = details.settings.final_role(*level, own) {
                put(
                    frame,
                    Paragraph::new(Span::styled(
                        fit(&format!(" Careful: {why}."), width),
                        Style::new().fg(theme.unread),
                    )),
                    line_at(inner.height.saturating_sub(2)),
                );
            }
            draw_buttons(
                frame,
                app,
                buttons,
                &[
                    (
                        "←→  choose",
                        HitAction::RoomInfo(InfoAction::RoleStep(true)),
                    ),
                    ("Enter  set", HitAction::RoomInfo(InfoAction::Confirm)),
                    ("Esc  cancel", HitAction::RoomInfo(InfoAction::Back)),
                ],
            );
        }
        InfoMode::List => {
            let first = inner.height.saturating_sub(button_lines);
            for (offset, row) in person.iter().chain(&room).enumerate() {
                draw_buttons(frame, app, line_at(first + offset as u16), row);
            }
        }
    }
    people_seen
}

/// A room's settings: who may join, who reads the history, encryption,
/// and what each permission needs, each row with its value; the one under
/// the cursor says below what can be done with it.
fn draw_room_settings(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    state: &crate::app::RoomSettingsDialog,
) {
    let rows = state.rows();
    let width = 76u16.min(area.width.saturating_sub(2));
    // Room for the longest hint there is, so the dialog keeps its size.
    let height = (rows.len() as u16).saturating_add(8);
    let Some(inner) = dialog(frame, app, area, "Room settings", width, height) else {
        return;
    };
    // Enter changes the row under the cursor: where that is not drawn,
    // nobody sees what.
    let hits = app.hits.len();
    if !room_settings_content(frame, app, inner, state, 2) {
        app.hits.truncate(hits);
        unseen(frame, app, area);
    }
}

/// What the room settings show, inside `inner`: the dialog's or the
/// panel's. The hint below takes `hint_lines`, whatever it says, so that
/// the rows do not move. False where it is too low to draw the row under
/// the cursor, which its keys are about: then they must not be taken.
fn room_settings_content(
    frame: &mut Frame,
    app: &mut App,
    inner: Rect,
    state: &crate::app::RoomSettingsDialog,
    hint_lines: u16,
) -> bool {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let rows = state.rows();
    let hint = wrap(&state.hint(), usize::from(inner.width.saturating_sub(1)));
    // Where a label and its value do not fit side by side, the value goes
    // under the label.
    let two_lines = inner.width < 56;
    let per: u16 = if two_lines { 2 } else { 1 };
    let label_width = if two_lines {
        usize::from(inner.width.saturating_sub(1))
    } else {
        30.min(usize::from(inner.width) / 2)
    };
    let mut buttons = vec![("←→  choose", HitAction::RoomSetting(state.cursor))];
    if state.chosen.is_some() {
        buttons.push(("Enter  set", HitAction::RoomSettingSet));
    }
    buttons.push(("Esc  back", HitAction::RoomSettingBack));
    // As many lines as the most buttons take.
    let button_lines = button_rows(
        inner.width,
        &[
            ("←→  choose", HitAction::RoomSettingSet),
            ("Enter  set", HitAction::RoomSettingSet),
            ("Esc  back", HitAction::RoomSettingBack),
        ],
    )
    .len() as u16;
    // Headings between the parts: the room, then the permissions.
    let mut y = 0u16;
    let visible = inner.height.saturating_sub(hint_lines + button_lines + 2);
    let slots = usize::from(visible / per);
    let first = state.cursor.saturating_sub(slots.saturating_sub(2));
    let mut cursor_shown = false;
    for (index, row) in rows.iter().enumerate().skip(first) {
        if index == 3 || (index == first && index > 3) {
            put(
                frame,
                Paragraph::new(Span::styled(
                    " Who may (by role)",
                    dim.add_modifier(Modifier::BOLD),
                )),
                line_at(inner, y),
            );
            y += 1;
        }
        if y + per > visible {
            break;
        }
        let label = row.label.as_str();
        let selected = index == state.cursor;
        cursor_shown |= selected;
        let changeable = !row.choices.is_empty();
        let chosen = selected && state.chosen.is_some();
        let value = state.value(index);
        let value = if chosen {
            format!("◂ {value} ▸")
        } else {
            value.to_owned()
        };
        let mut style = if changeable {
            Style::new().fg(theme.fg)
        } else {
            dim
        };
        if selected {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let value_style = if chosen {
            style.add_modifier(Modifier::BOLD)
        } else {
            style
        };
        let label = Span::styled(
            format!(" {:<label_width$} ", fit(label, label_width)),
            style,
        );
        let lines = if two_lines {
            vec![
                Line::from(label),
                Line::from(Span::styled(
                    format!(
                        "   {}",
                        fit(&value, usize::from(inner.width.saturating_sub(3)))
                    ),
                    value_style,
                )),
            ]
        } else {
            vec![Line::from(vec![
                label,
                Span::styled(
                    fit(
                        &value,
                        usize::from(inner.width).saturating_sub(label_width + 3),
                    ),
                    value_style,
                ),
            ])]
        };
        for line in lines {
            let rect = line_at(inner, y);
            put(frame, Paragraph::new(line).style(style), rect);
            app.hits.push(Hit {
                rect,
                action: HitAction::RoomSetting(index),
            });
            y += 1;
        }
    }
    let below = inner.height.saturating_sub(button_lines + 1 + hint_lines);
    for (offset, line) in hint.iter().take(usize::from(hint_lines)).enumerate() {
        let style = if state.chosen.is_some() {
            Style::new().fg(theme.unread)
        } else {
            dim
        };
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {line}"), style)),
            line_at(inner, below + offset as u16),
        );
    }
    let first_button = inner.height.saturating_sub(button_lines);
    for (offset, row) in button_rows(inner.width, &buttons).iter().enumerate() {
        draw_buttons(
            frame,
            app,
            line_at(inner, first_button + offset as u16),
            row,
        );
    }
    cursor_shown
}

/// The versions of an edited message, oldest first, each under when it
/// was written.
fn draw_edit_history(
    frame: &mut Frame,
    app: &mut App,
    area: Rect,
    state: &crate::app::EditHistory,
) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let width = 76u16.min(area.width.saturating_sub(2));
    let text_width = usize::from(width.saturating_sub(6));
    let mut lines: Vec<Line> = Vec::new();
    match &state.versions {
        None => lines.push(Line::from(Span::styled(" Loading…", dim))),
        Some(versions) if versions.is_empty() => lines.push(Line::from(Span::styled(
            " The edits could not be loaded.",
            dim,
        ))),
        Some(versions) => {
            for (index, version) in versions.iter().enumerate() {
                let when = Local
                    .timestamp_millis_opt(version.ts_ms as i64)
                    .single()
                    .map(|t| t.format("%-d %b %Y, %H:%M").to_string())
                    .unwrap_or_default();
                let what = match index {
                    0 => "Sent",
                    _ if index + 1 == versions.len() => "Edited (as shown)",
                    _ => "Edited",
                };
                if index > 0 {
                    lines.push(Line::default());
                }
                lines.push(Line::from(vec![
                    Span::styled(
                        format!(" {what}"),
                        Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!("  {when}"), dim),
                ]));
                for text_line in version.body.lines() {
                    for piece in wrap(text_line, text_width) {
                        lines.push(Line::from(Span::styled(
                            format!("   {piece}"),
                            Style::new().fg(theme.fg),
                        )));
                    }
                }
            }
        }
    }
    let height = (lines.len() as u16)
        .saturating_add(4)
        .min(area.height.saturating_sub(2))
        .max(8);
    let Some(inner) = dialog(frame, app, area, "Edits", width, height) else {
        return;
    };
    let shown = usize::from(inner.height.saturating_sub(2));
    let first = state.scroll.min(lines.len().saturating_sub(shown));
    // Kept as drawn, so that ↑ moves at once after ↓ past the end.
    if let Some(dialog) = app.overlays.get_mut::<crate::app::EditHistory>() {
        dialog.scroll = first;
    }
    for (offset, line) in lines.into_iter().skip(first).take(shown).enumerate() {
        put(frame, Paragraph::new(line), line_at(inner, offset as u16));
    }
    put(
        frame,
        Paragraph::new(Span::styled(" ↑↓ scroll · Esc close", dim)),
        line_at(inner, inner.height.saturating_sub(1)),
    );
}

/// The first row of a list drawn from the second row of `inner` to the
/// one above its last (the help's), so that the cursor's row is shown: a
/// row nobody sees is not one a key acts on.
fn first_shown(inner: Rect, cursor: usize) -> usize {
    let shown = usize::from(inner.height.saturating_sub(2)).max(1);
    cursor.saturating_sub(shown - 1)
}

/// The dialog for putting a room into one of the user's own sections.
fn draw_sections(frame: &mut Frame, app: &mut App, area: Rect, picker: SectionPicker) {
    let theme = app.theme;
    let rows = app.section_picker_rows();
    let room = app
        .state
        .rooms
        .iter()
        .find(|room| room.id == picker.room)
        .map(|room| room.name.clone())
        .unwrap_or_default();
    let title = format!("Section for {}", fit(&room, 30));
    let Some(inner) = dialog(frame, app, area, &title, 60, rows_for(rows.len(), 5)) else {
        return;
    };
    let dim = Style::new().fg(theme.dim);
    let new_row = app.state.sections.len();

    let cursor = app.section_picker_cursor();
    let first = first_shown(inner, cursor);
    for (index, (label, current)) in rows.iter().enumerate().skip(first) {
        let row = Rect {
            y: inner.y + 1 + (index - first) as u16,
            height: 1,
            ..inner
        };
        // The last row is the help's.
        if row.y >= inner.bottom().saturating_sub(1) {
            break;
        }
        let mut style = Style::new().fg(theme.fg);
        if index == cursor {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let line = match picker.naming.as_ref().filter(|_| index == new_row) {
            Some(input) => {
                let (shown, column) = input.view((row.width as usize).saturating_sub(9));
                frame.set_cursor_position((row.x + 9 + column, row.y));
                Line::from(vec![
                    Span::styled("   Name: ", Style::new().fg(theme.accent)),
                    Span::styled(shown, Style::new().fg(theme.fg)),
                ])
            }
            None => {
                let mark = if *current { " ✓ " } else { "   " };
                Line::from(Span::styled(format!("{mark}{label}"), style))
            }
        };
        let row_style = if picker.naming.is_some() && index == new_row {
            Style::new()
        } else {
            style
        };
        put(frame, Paragraph::new(line).style(row_style), row);
        if let Some(target) = app.section_picker_row(index) {
            app.hits.push(Hit {
                rect: row,
                action: HitAction::SectionPick(target),
            });
        }
    }

    let help = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    let text = if picker.naming.is_some() {
        " name, or Parent/Name for a subsection · Enter · Esc"
    } else {
        " ↑↓ choose · Enter or click · Esc close"
    };
    put(frame, Paragraph::new(Span::styled(text, dim)), help);
}

/// The menu a right-click on a room opens, next to where the click was.
fn draw_room_menu(frame: &mut Frame, app: &mut App, area: Rect, menu: RoomMenu) {
    let rows = app.room_menu_rows();
    if rows.is_empty() {
        return;
    }
    let theme = app.theme;
    let width = rows
        .iter()
        .map(|(_, label)| label.width())
        .max()
        .unwrap_or(0) as u16
        + 4;
    let height = rows_for(rows.len(), 2);
    if area.width < width || area.height < height {
        return unseen(frame, app, area);
    }
    let rect = Rect {
        // Just below the click, so the room stays in view.
        x: menu.x.min(area.right() - width),
        y: (menu.y + 1).min(area.bottom() - height),
        width,
        height,
    };
    app.hits.push(Hit {
        rect,
        action: HitAction::Blocked,
    });
    put(frame, Clear, rect);
    let block = panel(&theme, true);
    let inner = block.inner(rect);
    put(frame, block, rect);
    for (index, (item, label)) in rows.iter().enumerate() {
        let row = Rect {
            y: inner.y + index as u16,
            height: 1,
            ..inner
        };
        let mut style = Style::new().fg(theme.fg);
        if index == menu.cursor {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        put(frame, Paragraph::new(format!(" {label}")).style(style), row);
        app.hits.push(Hit {
            rect: row,
            action: HitAction::RoomMenuPick(*item),
        });
    }
}

/// The dialog for renaming, reordering and removing sections.
fn draw_section_manager(frame: &mut Frame, app: &mut App, area: Rect, manager: SectionManager) {
    let theme = app.theme;
    // What each can do, by core's rules.
    let sections = app.state.sections.rows(&app.state.prefs);
    // A removal asked about: what goes with it, over two lines above
    // the keys (a section the question names need not be in view).
    let question = manager
        .removing
        .as_deref()
        .and_then(|name| app.removal_question(name));
    let foot: u16 = if question.is_some() { 3 } else { 1 };
    let Some(inner) = dialog(
        frame,
        app,
        area,
        "Sections",
        72,
        rows_for(sections.len(), 4 + foot),
    ) else {
        return;
    };
    // Where the list is, with one row of help under it.
    let list = Rect {
        height: inner.height.saturating_sub(foot - 1),
        ..inner
    };
    let dim = Style::new().fg(theme.dim);
    type MakeEdit = fn(usize) -> SectionEdit;
    type Offered = fn(&crate::sections::SectionRow) -> bool;
    let buttons: [(&str, MakeEdit, Offered); 4] = [
        (" ↑ ", SectionEdit::Up, |row| row.up),
        (" ↓ ", SectionEdit::Down, |row| row.down),
        (" rename ", SectionEdit::Rename, |_| true),
        (" delete ", SectionEdit::Delete, |_| true),
    ];
    // Before them: whether the unread view lists the section too.
    let unread_width = " ○ in unread ".width();
    let buttons_width: usize = unread_width
        + buttons
            .iter()
            .map(|(label, _, _)| label.width())
            .sum::<usize>();

    let first = first_shown(list, manager.cursor);
    for (index, section) in sections.iter().enumerate().skip(first) {
        let row = Rect {
            y: inner.y + 1 + (index - first) as u16,
            height: 1,
            ..inner
        };
        // The last row is the help's.
        if row.y >= list.bottom().saturating_sub(1) {
            break;
        }
        if let Some(input) = manager
            .renaming
            .as_ref()
            .filter(|_| index == manager.cursor)
        {
            let (shown, column) = input.view((row.width as usize).saturating_sub(7));
            frame.set_cursor_position((row.x + 7 + column, row.y));
            let line = Line::from(vec![
                Span::styled(" Name: ", Style::new().fg(theme.accent)),
                Span::styled(shown, Style::new().fg(theme.fg)),
            ]);
            put(frame, Paragraph::new(line), row);
            continue;
        }
        let mut style = Style::new().fg(theme.fg);
        if index == manager.cursor {
            style = style.bg(theme.selection_bg).fg(theme.selection_fg);
        }
        let count = format!("{} ", section.rooms);
        let name_width = (row.width as usize).saturating_sub(buttons_width + count.width() + 1);
        let label = match section.depth {
            0 => section.label.clone(),
            _ => format!("  └ {}", section.label),
        };
        let name = fit(&label, name_width);
        let mut spans = vec![
            Span::styled(format!(" {name:<name_width$}"), style),
            Span::styled(count.clone(), style.fg(theme.dim)),
        ];
        app.hits.push(Hit {
            rect: row,
            action: HitAction::SectionEdit(SectionEdit::Select(index)),
        });
        // Where the buttons are drawn: after the name and the count,
        // which on a narrow screen is further right than the row's end
        // less their width.
        let before = 1 + name.width().max(name_width) + count.width();
        let mut x = row.x.saturating_add(before as u16);
        // A subsection is listed with its parent: shown, but not its own.
        let (mark, mark_style) = match section.unread {
            crate::sections::Unread::Picked => (" ● in unread ", style.fg(theme.unread)),
            crate::sections::Unread::Inherited => (" ● in unread ", style.fg(theme.dim)),
            crate::sections::Unread::No => (" ○ in unread ", style.fg(theme.dim)),
        };
        spans.push(Span::styled(mark, mark_style));
        // Only as far as the row goes: what is cut off is not clicked.
        let mut button = |x: u16, width: u16, action: HitAction| {
            let width = width.min(row.right().saturating_sub(x));
            if width > 0 {
                app.hits.push(Hit {
                    rect: Rect { x, width, ..row },
                    action,
                });
            }
        };
        button(
            x,
            unread_width as u16,
            HitAction::SectionEdit(SectionEdit::Unread(index)),
        );
        x = x.saturating_add(unread_width as u16);
        // A move it cannot make is drawn dim, and not clicked.
        for (label, edit, offered) in buttons {
            let width = label.width() as u16;
            if offered(section) {
                spans.push(Span::styled(label, style.fg(theme.accent)));
                button(x, width, HitAction::SectionEdit(edit(index)));
            } else {
                spans.push(Span::styled(label, style.fg(theme.dim)));
            }
            x = x.saturating_add(width);
        }
        put(frame, Paragraph::new(Line::from(spans)).style(style), row);
    }

    let help = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    if let Some(question) = &question {
        let asked = Rect {
            y: inner.bottom().saturating_sub(3),
            height: 2,
            ..inner
        };
        let lines = wrap(question, (asked.width as usize).saturating_sub(1));
        for (offset, line) in lines.into_iter().take(2).enumerate() {
            let line = format!(" {line}");
            let row = Rect {
                y: asked.y + offset as u16,
                height: 1,
                ..asked
            };
            put(
                frame,
                Paragraph::new(Span::styled(line, Style::new().fg(theme.unread))),
                row,
            );
        }
    }
    let text = if question.is_some() {
        " d or y remove it · any other key keeps it"
    } else if manager.renaming.is_some() {
        " new name; Parent/Name nests it · Enter save · Esc cancel"
    } else {
        " ↑↓ choose · J K move · r rename · d delete · u in unread view · Esc"
    };
    put(frame, Paragraph::new(Span::styled(text, dim)), help);
}

/// The emoji picker: a search line, the grid of emoji with their groups'
/// titles, the name of the one under the cursor.
fn draw_emoji_picker(frame: &mut Frame, app: &mut App, area: Rect, picker: EmojiPicker) {
    let theme = app.theme;
    let dim = Style::new().fg(theme.dim);
    let width = share(area.width, 3, 4).clamp(36, 4 + 16 * CELL_WIDTH);
    let height = share(area.height, 4, 5).max(12);
    let title = match picker.target {
        PickFor::React(_) => "React with",
        PickFor::Insert => "Emoji",
    };
    let Some(inner) = dialog(frame, app, area, title, width, height) else {
        return;
    };

    // Search line.
    let (query, column) = picker.search.view((inner.width as usize).saturating_sub(3));
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(" / ", Style::new().fg(theme.accent)),
            Span::styled(query, Style::new().fg(theme.fg)),
        ])),
        Rect { height: 1, ..inner },
    );
    frame.set_cursor_position((inner.x + 3 + column, inner.y));

    // The grid is laid out for the width it has; the picker keeps that for
    // its keys.
    let list = Rect {
        y: inner.y + 2,
        height: inner.height.saturating_sub(4),
        ..inner
    };
    let columns = (list.width / CELL_WIDTH).max(1) as usize;
    let page = (list.height as usize).max(1);
    let resized = picker.columns != columns || picker.page != page;
    if let Some(state) = app.overlays.get_mut::<EmojiPicker>() {
        state.columns = columns;
        state.page = page;
    }
    let grid = app.emoji_grid();
    let Some(state) = app.overlays.get_mut::<EmojiPicker>() else {
        return;
    };
    if resized {
        crate::app::emoji_picker_reveal(state, &grid);
    }
    state.scroll = state.scroll.min(grid.rows.len().saturating_sub(page));
    let (cursor, scroll) = (state.cursor, state.scroll);

    if grid.emoji.is_empty() {
        put(
            frame,
            Paragraph::new(Span::styled(" No emoji by that name", dim)),
            Rect { height: 1, ..list },
        );
    }
    // Where the grid has no line (`page` is one even then, for the
    // keys), no emoji is drawn nor to be clicked, and none is picked.
    let seen = usize::from(list.height);
    for (offset, row) in grid.rows.iter().skip(scroll).take(seen).enumerate() {
        let y = list.y + offset as u16;
        match row {
            GridRow::Title(title) => put(
                frame,
                Paragraph::new(Span::styled(
                    format!(" {title}"),
                    Style::new().fg(theme.accent).add_modifier(Modifier::BOLD),
                )),
                Rect {
                    y,
                    height: 1,
                    ..list
                },
            ),
            GridRow::Emoji { start, end } => {
                for (column, index) in (*start..*end).enumerate() {
                    let cell = Rect {
                        x: list.x + column as u16 * CELL_WIDTH,
                        y,
                        width: CELL_WIDTH,
                        height: 1,
                    };
                    let style = if index == cursor {
                        Style::new().bg(theme.selection_bg).fg(theme.selection_fg)
                    } else {
                        Style::new().fg(theme.fg)
                    };
                    put(
                        frame,
                        Paragraph::new(format!(" {}", grid.emoji[index].0)).style(style),
                        cell,
                    );
                    app.hits.push(Hit {
                        rect: cell,
                        action: HitAction::EmojiPick(grid.emoji[index].0.clone()),
                    });
                }
            }
        }
    }

    // What the emoji under the cursor is called, and the keys.
    let name_row = Rect {
        y: inner.bottom().saturating_sub(2),
        height: 1,
        ..inner
    };
    if let Some((emoji, _)) = grid.emoji.get(cursor) {
        let name = emojis::get(emoji)
            .map(|found| {
                let codes: Vec<String> =
                    found.shortcodes().map(|code| format!(":{code}:")).collect();
                format!("{}  {}", found.name(), codes.join(" "))
            })
            .unwrap_or_default();
        put(
            frame,
            Paragraph::new(Line::from(vec![
                Span::raw(format!(" {emoji}  ")),
                Span::styled(
                    fit(&name, (name_row.width as usize).saturating_sub(6)),
                    Style::new().fg(theme.fg),
                ),
            ])),
            name_row,
        );
    }
    let help = Rect {
        y: inner.bottom().saturating_sub(1),
        height: 1,
        ..inner
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            fit(
                " Type to search · arrows move · Enter picks · Esc closes",
                help.width as usize,
            ),
            dim,
        )),
        help,
    );
    if seen == 0 && !grid.emoji.is_empty() {
        unseen(frame, app, area);
    }
}

fn draw_search(frame: &mut Frame, app: &mut App, area: Rect, search: Search) {
    let theme = app.theme;
    let width = share(area.width, 4, 5).max(50);
    let height = share(area.height, 3, 4).max(12);
    let Some(inner) = dialog(frame, app, area, "Search", width, height) else {
        return;
    };
    let dim = Style::new().fg(theme.dim);

    // Query line.
    let query_row = Rect { height: 1, ..inner };
    let (query, column) = search
        .input
        .view((query_row.width as usize).saturating_sub(3));
    put(
        frame,
        Paragraph::new(Line::from(vec![
            Span::styled(" / ", Style::new().fg(theme.accent)),
            Span::styled(query, Style::new().fg(theme.fg)),
        ])),
        query_row,
    );
    frame.set_cursor_position((query_row.x + 3 + column, query_row.y));

    // Scope switch.
    let scope_row = Rect {
        y: inner.y + 1,
        height: 1,
        ..inner
    };
    let chosen = Style::new()
        .fg(theme.selection_fg)
        .bg(theme.selection_bg)
        .add_modifier(Modifier::BOLD);
    let labels = [(" This chat ", false), (" All chats ", true)];
    let mut spans = vec![Span::raw(" ")];
    let mut x = scope_row.x + 1;
    for (label, all_chats) in labels {
        let style = if search.all_chats == all_chats {
            chosen
        } else {
            dim
        };
        spans.push(Span::styled(label, style));
        spans.push(Span::raw(" "));
        let label_width = label.width() as u16;
        app.hits.push(Hit {
            rect: Rect {
                x,
                width: label_width,
                ..scope_row
            },
            action: HitAction::SearchScope(all_chats),
        });
        x += label_width + 1;
    }
    spans.push(Span::styled(" Tab switches", dim));
    put(frame, Paragraph::new(Line::from(spans)), scope_row);

    // Results.
    let list = Rect {
        y: inner.y + 3,
        height: inner.height.saturating_sub(4),
        ..inner
    };
    let status = if search.waiting {
        "Searching…".to_owned()
    } else if search.searched.is_none() {
        "Type what you are looking for and press Enter.".to_owned()
    } else if search.hits.is_empty() {
        "Nothing found. Only messages this device has loaded, and unencrypted history on the server, can be searched.".to_owned()
    } else {
        String::new()
    };
    if !status.is_empty() {
        put(
            frame,
            Paragraph::new(Span::styled(format!(" {status}"), dim))
                .wrap(ratatui::widgets::Wrap { trim: true }),
            list,
        );
    } else {
        let visible = list.height as usize;
        let first = (search.selected + 1).saturating_sub(visible);
        let terms = crate::search::terms(search.input.text());
        for (offset, hit) in search.hits.iter().enumerate().skip(first).take(visible) {
            let row = Rect {
                y: list.y + (offset - first) as u16,
                height: 1,
                ..list
            };
            let mut style = Style::new().fg(theme.fg);
            if offset == search.selected {
                style = style.bg(theme.selection_bg).fg(theme.selection_fg);
            }
            let when = short_date(hit.ts_ms);
            let mut head = format!(" {when}  ");
            if search.all_chats {
                head.push_str(&fit(&hit.room_name, 18));
                head.push_str(" · ");
            }
            head.push_str(&fit(&hit.sender, 16));
            head.push_str(": ");
            let room = (row.width as usize).saturating_sub(head.width() + 1);
            let text = crate::search::snippet(&hit.text, &terms, room);
            let line = Line::from(vec![
                Span::styled(
                    head,
                    style.fg(if offset == search.selected {
                        theme.selection_fg
                    } else {
                        theme.dim
                    }),
                ),
                Span::styled(fit(&text, room), style),
            ]);
            put(frame, Paragraph::new(line).style(style), row);
            app.hits.push(Hit {
                rect: row,
                action: HitAction::SearchHit {
                    room: hit.room.clone(),
                    event_id: hit.event_id.clone(),
                },
            });
        }
    }

    let help = Rect {
        y: inner.bottom() - 1,
        height: 1,
        ..inner
    };
    let count = if search.hits.is_empty() {
        String::new()
    } else {
        format!("{} found · ", search.hits.len())
    };
    put(
        frame,
        Paragraph::new(Span::styled(
            format!(" {count}Enter search / open · ↑↓ choose · Esc close"),
            dim,
        )),
        help,
    );
    // Enter opens the hit chosen: not one of a list without a line.
    let listed = !search.hits.is_empty() && !search.waiting && search.searched.is_some();
    if listed && list.height == 0 {
        unseen(frame, app, area);
    }
}

fn short_date(ts_ms: u64) -> String {
    Local
        .timestamp_millis_opt(ts_ms as i64)
        .single()
        .map(|t| t.format("%d %b %H:%M").to_string())
        .unwrap_or_default()
}

/// Render the UI into plain text (no colours), for tests and `--snapshot`.
pub fn render_to_text(app: &mut App, width: u16, height: u16) -> String {
    let backend = ratatui::backend::TestBackend::new(width, height);
    let mut terminal = ratatui::Terminal::new(backend).expect("test backend cannot fail");
    terminal
        .draw(|frame| draw(frame, app))
        .expect("test backend cannot fail");
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..buffer.area.height {
        let mut row = String::new();
        let mut x = 0;
        while x < buffer.area.width {
            let symbol = buffer[(x, y)].symbol();
            row.push_str(symbol);
            // A double-width character also owns the next cell.
            x += symbol.width().max(1) as u16;
        }
        out.push_str(row.trim_end());
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::accounts::FrontEnd as _;
    use crossterm::event::{Event, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

    use super::*;
    use crate::{
        matrix::{Command, Update},
        model::{PollAnswer, Preview, Reaction, RoomEntry, VerifyState},
        theme::THEMES,
        verify::VerifyInput,
    };

    fn sample() -> App {
        let mut app = App::new(THEMES[0], "@me:example.org".into());
        app.tell(Update::Rooms(vec![
            RoomEntry {
                id: "!lunch".into(),
                name: "Lunch Club".into(),
                topic: "Where we eat".into(),
                unread: 3,
                ..RoomEntry::default()
            },
            RoomEntry {
                id: "!dev".into(),
                name: "Dev Chat".into(),
                ..RoomEntry::default()
            },
            RoomEntry {
                id: "!amy".into(),
                name: "Amy Winter".into(),
                is_dm: true,
                mentions: 1,
                unread: 1,
                ..RoomEntry::default()
            },
        ]));
        app.state.accounts[0].sync = SyncStatus::Online;
        app
    }

    #[test]
    fn control_characters_in_other_people_s_text_never_reach_the_terminal() {
        let mut app = sample();
        app.tell(Update::Rooms(vec![RoomEntry {
            id: "!evil".into(),
            name: "Evil\u{1b}]52;c;aGk=\u{7}room\u{202e}".into(),
            topic: "a\tb\rc\u{9b}31m".into(),
            ..RoomEntry::default()
        }]));
        app.state.open_room = Some("!evil".into());
        app.notice = Some("oops\u{1b}[2J".into());
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("Evil"), "{screen}");
        assert!(
            !screen.contains(|c: char| c != '\n' && unsafe_on_screen(c)),
            "{screen:?}"
        );
        // The text around them stays, a tab or line end as a space
        // (`fit`; ratatui 0.30 leaves control characters out itself, and
        // `scrub` is what makes sure, whatever a widget does).
        assert!(screen.contains("a b c"), "{screen}");
    }

    #[test]
    fn keycaps_are_circled_digits_for_windows_and_the_rest_stays() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 20, 1));
        buffer.set_string(
            0,
            0,
            "1\u{fe0f}\u{20e3}0\u{20e3}#\u{fe0f}\u{20e3}🔟 7",
            Style::default(),
        );
        keycaps_as_digits(&mut buffer);
        let symbols: Vec<&str> = buffer.content.iter().map(|cell| cell.symbol()).collect();
        // The first keycap was two columns and stays so, the second one.
        assert_eq!(symbols[..3], ["❶", " ", "⓿"]);
        assert_eq!(symbols[3], "#\u{fe0f}\u{20e3}");
        assert_eq!(symbols[5], "🔟");
        assert_eq!(symbols[8], "7");
        assert_eq!(keycap_digit("12\u{20e3}"), None);
    }

    #[test]
    fn a_low_terminal_shows_the_setting_under_the_cursor() {
        let last = Setting::ALL.len() - 1;
        let mut app = sample();
        app.overlays.open(SettingsDialog {
            cursor: last,
            edit: None,
        });
        let low = render_to_text(&mut app, 80, 24);
        assert!(low.contains(Setting::ALL[last].label()), "{low}");
        assert!(low.contains("Esc close"), "{low}");
        // And what is not drawn is not there to be changed by a click.
        let rows = app
            .hits
            .iter()
            .filter(|hit| matches!(hit.action, HitAction::Setting(_)))
            .count();
        assert!(rows < Setting::ALL.len());
        let all = render_to_text(&mut app, 80, 40);
        assert!(all.contains(Setting::ALL[0].label()) && all.contains(Setting::ALL[last].label()));
    }

    #[test]
    fn a_setting_s_note_is_read_whole_at_any_width() {
        // Every word of every note is on the screen, in order, on a wide
        // terminal, a narrow one and a low one (GitHub #1: the note of
        // "Link previews" ended at the dialog's edge, before what it
        // warns of).
        for (width, height) in [(100, 40), (60, 40), (40, 40), (80, 24), (50, 16)] {
            for (cursor, setting) in Setting::ALL.into_iter().enumerate() {
                let Some(note) = setting.note() else { continue };
                let mut app = sample();
                app.overlays.open(SettingsDialog { cursor, edit: None });
                let screen = render_to_text(&mut app, width, height);
                let mut rest = screen.as_str();
                // A word is whole, or (a web address) goes on in the
                // next line.
                let after = |rest: &str, part: &str| rest.find(part).map(|at| at + part.len());
                for word in note.split_whitespace() {
                    let found = after(rest, word).or_else(|| {
                        (1..word.len()).find_map(|cut| {
                            let first = after(rest, &word[..cut])?;
                            Some(first + after(&rest[first..], &word[cut..])?)
                        })
                    });
                    let Some(end) = found else {
                        panic!("{width}x{height}: {word:?} of {note:?} is missing\n{screen}");
                    };
                    rest = &rest[end..];
                }
                assert!(screen.contains(setting.label()), "{screen}");
            }
        }
    }

    #[test]
    fn a_secret_setting_says_how_it_is_kept_and_how_it_is_cleared() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        app.state.prefs.languagetool_api_key = "s3cret".into();
        let cursor = Setting::Pref("languagetool_api_key").index();
        app.overlays.open(SettingsDialog { cursor, edit: None });
        let screen = render_to_text(&mut app, 100, 44);
        assert!(screen.contains("set (hidden)"), "{screen}");
        assert!(screen.contains("Del to clear"), "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 100, 44);
        assert!(screen.contains("Enter save (empty: keep)"), "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Delete)));
        let screen = render_to_text(&mut app, 100, 44);
        assert!(!screen.contains("set (hidden)"), "{screen}");
        assert_eq!(app.state.prefs.languagetool_api_key, "");

        // Another row has neither.
        app.overlays.close::<SettingsDialog>();
        app.overlays.open(SettingsDialog {
            cursor: 0,
            edit: None,
        });
        let screen = render_to_text(&mut app, 100, 44);
        assert!(!screen.contains("Del to clear"), "{screen}");
    }

    /// The first room's info with us (an admin) and Amy in it, open as
    /// a dialog, the cursor on Amy.
    fn info_about_amy(app: &mut App) {
        use crate::model::{RoomDetails, RoomMember};
        let room = app.state.rooms[0].id.clone();
        let me = app.own_user_in(&room);
        let member = |id: &str, name: &str, level: i64| RoomMember {
            user_id: id.into(),
            name: name.into(),
            level,
            ..RoomMember::default()
        };
        let mut details = RoomDetails {
            room,
            name: "Lunch".into(),
            members: vec![member(&me, "Me", 100), member("@amy:x", "Amy", 0)],
            can_kick: true,
            can_ban: true,
            ..RoomDetails::default()
        };
        details.settings.own_level = 100;
        app.tell(Update::RoomDetails(details));
        if let Some(info) = app.overlays.get_mut::<crate::app::RoomInfo>() {
            info.cursor = 1;
        }
        if let Some(panel) = &mut app.panel {
            panel.info.cursor = 1;
        }
    }

    #[test]
    fn a_room_info_that_shows_none_of_its_people_does_nothing_to_one() {
        use crate::app::{InfoMode, RoomInfo};
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        let room = app.state.rooms[0].id.clone();
        let mut commands = Vec::new();
        app.open_room_info(room, &mut commands);
        info_about_amy(&mut app);
        let mode = |app: &App| app.overlays.get::<RoomInfo>().map(|info| info.mode.clone());

        // Tall enough for a line of the list: the key asks about her.
        let screen = render_to_text(&mut app, 100, 14);
        assert!(screen.contains("@amy:x") && !app.overlay_unseen, "{screen}");
        app.on_event(key(KeyCode::Char('x')));
        assert!(matches!(mode(&app), Some(InfoMode::Confirm(_))));
        app.on_event(key(KeyCode::Char('n')));
        assert!(matches!(mode(&app), Some(InfoMode::List)));

        // One row lower nobody is listed: no key removes, bans or
        // writes to the one the cursor is on.
        for height in 8..=13 {
            let screen = render_to_text(&mut app, 100, height);
            assert!(!screen.contains("@amy:x"), "{height}\n{screen}");
            assert!(screen.contains("too small"), "{height}\n{screen}");
            for pressed in ['x', 'b', 'm', 'r'] {
                let commands = app.on_event(key(KeyCode::Char(pressed)));
                assert!(commands.is_empty(), "{height} {pressed}: {commands:?}");
                assert!(
                    matches!(mode(&app), Some(InfoMode::List)),
                    "{height} {pressed}"
                );
            }
            assert!(app.on_event(key(KeyCode::Enter)).is_empty(), "{height}");
            // Nor does a click on what is still drawn of its buttons.
            if screen.contains("x  remove") {
                click(&mut app, "x  remove", &screen);
                assert!(matches!(mode(&app), Some(InfoMode::List)), "{height}");
            }
        }
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<RoomInfo>());
    }

    #[test]
    fn the_info_panel_that_shows_none_of_its_people_does_nothing_to_one() {
        use crate::app::InfoMode;
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        app.state.open_room = Some(app.state.rooms[0].id.clone());
        render_to_text(&mut app, 160, 30);
        let mut commands = Vec::new();
        app.show_room_info(app.state.rooms[0].id.clone(), &mut commands);
        assert!(app.panel.is_some() && app.focus == Focus::Panel);
        info_about_amy(&mut app);
        let mode = |app: &App| app.panel.as_ref().map(|panel| panel.info.mode.clone());

        let screen = render_to_text(&mut app, 160, 30);
        assert!(screen.contains("@amy:x"), "{screen}");
        app.on_event(key(KeyCode::Char('x')));
        assert!(matches!(mode(&app), Some(InfoMode::Confirm(_))));
        app.on_event(key(KeyCode::Char('n')));

        let screen = render_to_text(&mut app, 160, 10);
        assert!(!screen.contains("@amy:x"), "{screen}");
        click(&mut app, "x  remove", &screen);
        assert!(matches!(mode(&app), Some(InfoMode::List)));
        for pressed in ['x', 'b', 'm', 'r'] {
            let commands = app.on_event(key(KeyCode::Char(pressed)));
            assert!(commands.is_empty(), "{pressed}: {commands:?}");
            assert!(matches!(mode(&app), Some(InfoMode::List)), "{pressed}");
        }
        assert!(
            app.notice.as_deref().is_some_and(|n| n.contains("too low")),
            "{:?}",
            app.notice
        );
        // Esc gives the keys back, and a taller terminal the people.
        app.on_event(key(KeyCode::Esc));
        assert_eq!(app.focus, Focus::Composer);
        app.focus = Focus::Panel;
        render_to_text(&mut app, 160, 30);
        app.on_event(key(KeyCode::Char('x')));
        assert!(matches!(mode(&app), Some(InfoMode::Confirm(_))));
    }

    #[test]
    fn room_settings_that_do_not_show_the_row_under_the_cursor_change_nothing() {
        use crate::app::{RoomInfo, RoomSettingsDialog};
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));

        // The dialog, over the room info.
        let mut app = sample();
        let room = app.state.rooms[0].id.clone();
        app.open_room_info(room, &mut Vec::new());
        info_about_amy(&mut app);
        app.on_event(key(KeyCode::Char('s')));
        assert!(app.overlays.is_open::<RoomSettingsDialog>());
        let chosen = |app: &App| {
            app.overlays
                .get::<RoomSettingsDialog>()
                .and_then(|dialog| dialog.chosen)
        };
        let (mut low, mut tall) = (0, 0);
        for height in 8..=30 {
            let screen = render_to_text(&mut app, 100, height);
            if !screen.contains("Room settings") {
                // Too low for the dialog at all, which says so itself.
                assert!(app.overlay_unseen, "{height}\n{screen}");
                continue;
            }
            if screen.contains("Who may join") {
                tall += 1;
                assert!(!app.overlay_unseen, "{height}\n{screen}");
                continue;
            }
            low += 1;
            assert!(app.overlay_unseen, "{height}\n{screen}");
            assert!(
                !app.hits.iter().any(|hit| matches!(
                    hit.action,
                    HitAction::RoomSetting(_) | HitAction::RoomSettingSet
                )),
                "{height}\n{screen}"
            );
            // Enter would choose the row's next value, and set it.
            for _ in 0..2 {
                let commands = app.on_event(key(KeyCode::Enter));
                assert!(commands.is_empty(), "{height}: {commands:?}");
                assert_eq!(chosen(&app), None, "{height}");
            }
        }
        assert!(low > 0 && tall > 0, "{low} {tall}");
        // Seen again, Enter is taken.
        render_to_text(&mut app, 100, 30);
        app.on_event(key(KeyCode::Enter));
        assert!(chosen(&app).is_some());
        app.on_event(key(KeyCode::Esc));
        app.on_event(key(KeyCode::Esc));
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<RoomInfo>());

        // The panel's second page.
        let mut app = sample();
        app.state.open_room = Some(app.state.rooms[0].id.clone());
        render_to_text(&mut app, 160, 30);
        app.show_room_info(app.state.rooms[0].id.clone(), &mut Vec::new());
        info_about_amy(&mut app);
        app.on_event(key(KeyCode::Char('s')));
        let chosen = |app: &App| {
            let panel = app.panel.as_ref().expect("the panel");
            panel.settings.as_ref().expect("its settings").chosen
        };
        let (mut low, mut tall) = (0, 0);
        for height in 6..=30 {
            let screen = render_to_text(&mut app, 160, height);
            if screen.contains("Who may join") {
                tall += 1;
                assert!(!app.panel_unseen, "{height}\n{screen}");
                continue;
            }
            low += 1;
            assert!(app.panel_unseen, "{height}\n{screen}");
            assert!(
                !app.hits.iter().any(|hit| matches!(
                    hit.action,
                    HitAction::RoomSetting(_) | HitAction::RoomSettingSet
                )),
                "{height}\n{screen}"
            );
            for _ in 0..2 {
                let commands = app.on_event(key(KeyCode::Enter));
                assert!(commands.is_empty(), "{height}: {commands:?}");
                assert_eq!(chosen(&app), None, "{height}");
            }
            assert!(
                app.notice.as_deref().is_some_and(|n| n.contains("too low")),
                "{:?}",
                app.notice
            );
        }
        assert!(low > 0 && tall > 0, "{low} {tall}");
        // Esc still goes back to the room info; seen again, Enter is taken.
        render_to_text(&mut app, 160, 30);
        app.on_event(key(KeyCode::Enter));
        assert!(chosen(&app).is_some());
        render_to_text(&mut app, 160, 6);
        app.on_event(key(KeyCode::Esc));
        app.on_event(key(KeyCode::Esc));
        assert!(app.panel.as_ref().unwrap().settings.is_none());
    }

    #[test]
    fn a_forward_dialog_that_lists_no_room_forwards_to_none() {
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        open_lunch(&mut app);
        app.overlays.open(crate::app::Forward {
            event_id: "$1".into(),
            filter: Default::default(),
            on: Some("!dev".into()),
        });
        // At eight rows the dialog is there, without a line for rooms.
        let screen = render_to_text(&mut app, 100, 8);
        assert!(screen.contains("Forward to"), "{screen}");
        let listed = |app: &App| {
            app.hits
                .iter()
                .filter(|hit| matches!(hit.action, HitAction::ForwardTo(_)))
                .count()
        };
        assert_eq!(listed(&app), 0, "{screen}");
        assert!(app.overlay_unseen, "{screen}");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        assert!(app.overlays.is_open::<crate::app::Forward>());

        // One more and the room under the cursor shows: Enter forwards.
        let screen = render_to_text(&mut app, 100, 9);
        assert_eq!(listed(&app), 1, "{screen}");
        assert!(screen.contains("@ Dev Chat") || screen.contains("# Dev Chat"));
        assert!(!app.overlay_unseen, "{screen}");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(
            matches!(&commands[..], [Command::Forward { to, .. }] if *to == "!dev"),
            "{commands:?}"
        );

        // No room by that name: nothing to forward to, so it is typed on.
        let mut app = sample();
        open_lunch(&mut app);
        let mut filter = crate::input::Input::default();
        filter.set("no such room");
        app.overlays.open(crate::app::Forward {
            event_id: "$1".into(),
            filter,
            on: None,
        });
        render_to_text(&mut app, 100, 8);
        assert!(!app.overlay_unseen);
    }

    #[test]
    fn a_template_button_clicked_over_a_message_being_written_leaves_it() {
        let mut app = sample();
        open_lunch(&mut app);
        app.composer.set("half a thought");
        for button in ["+ poll", "+ file"] {
            let screen = render_to_text(&mut app, 110, 34);
            click(&mut app, button, &screen);
            assert_eq!(app.composer.text(), "half a thought", "{button}");
            let screen = render_to_text(&mut app, 110, 34);
            assert!(
                screen.contains("The message box is not empty: send or clear it first."),
                "{screen}"
            );
        }
    }

    #[test]
    fn a_search_that_shows_none_of_what_it_found_opens_none() {
        use crate::app::Search;
        use crate::model::SearchHit;
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        let mut search = Search {
            hits: vec![SearchHit {
                room: "!lunch".into(),
                room_name: "Lunch Club".into(),
                event_id: "$found".into(),
                sender: "Amy".into(),
                ts_ms: 1,
                text: "pizza tonight".into(),
            }],
            searched: Some(("pizza".into(), false)),
            ..Search::default()
        };
        search.input.set("pizza");
        app.overlays.open(search);

        // At eight rows the dialog is there, without a line for hits.
        let screen = render_to_text(&mut app, 100, 8);
        assert!(screen.contains("Search"), "{screen}");
        assert!(!screen.contains("pizza tonight"), "{screen}");
        assert!(app.overlay_unseen, "{screen}");
        let commands = app.on_event(key(KeyCode::Enter));
        assert!(commands.is_empty(), "{commands:?}");
        assert!(app.overlays.is_open::<Search>());

        // One more and it shows, and Enter goes there.
        let screen = render_to_text(&mut app, 100, 9);
        assert!(screen.contains("pizza tonight"), "{screen}");
        assert!(!app.overlay_unseen);
        app.on_event(key(KeyCode::Enter));
        assert!(!app.overlays.is_open::<Search>());

        // Nothing found yet: a query is typed and sent at any height.
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.overlays.open(Search::default());
        render_to_text(&mut app, 100, 8);
        assert!(!app.overlay_unseen);
    }

    #[test]
    fn an_emoji_picker_that_shows_no_emoji_takes_none() {
        use crate::app::{EmojiPicker, PickFor};
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.overlays.open(EmojiPicker::new(PickFor::Insert));

        let screen = render_to_text(&mut app, 100, 8);
        assert!(app.overlay_unseen, "{screen}");
        // No cell of the grid is there to be clicked either.
        assert!(
            !app.hits
                .iter()
                .any(|hit| matches!(hit.action, HitAction::EmojiPick(_))),
            "{screen}"
        );
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<EmojiPicker>());
        assert!(app.composer.is_empty());

        render_to_text(&mut app, 100, 9);
        assert!(!app.overlay_unseen);
        app.on_event(key(KeyCode::Enter));
        assert!(!app.overlays.is_open::<EmojiPicker>());
        assert!(!app.composer.is_empty());
    }

    #[test]
    fn dialogs_on_a_low_or_shrunk_terminal_lose_rows_and_do_not_end_the_program() {
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let sizes = || (1..=16u16).flat_map(|height| [(100, height), (40, height)]);

        // The identity reset's password prompt.
        let mut app = sample();
        app.overlays
            .open(ResetPrompt(crate::input::Input::default(), 0));
        for (width, height) in sizes() {
            render_to_text(&mut app, width, height);
        }
        assert!(render_to_text(&mut app, 100, 30).contains("Enter reset"));

        // The form for one more account, with a status line.
        let mut app = sample();
        app.overlays.open(AccountsDialog {
            cursor: 0,
            mode: crate::app::AccountsMode::Add(Box::default()),
        });
        assert!(app.overlays.is_open::<AccountsDialog>());
        for (width, height) in sizes() {
            render_to_text(&mut app, width, height);
        }

        // The format menu remembers where it opened; then the terminal
        // shrinks under it.
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.focus = Focus::Composer;
        render_to_text(&mut app, 100, 40);
        app.on_event(key(KeyCode::F(6)));
        assert!(app.overlays.is_open::<crate::app::FormatMenu>());
        assert!(render_to_text(&mut app, 100, 40).contains("Strikethrough"));
        for height in (1..40).rev() {
            render_to_text(&mut app, 100, height);
            render_to_text(&mut app, 40, height);
        }
    }

    #[test]
    fn all_seven_emoji_are_there_to_compare_on_a_low_terminal_too() {
        let names = ["Dog", "Cat", "Lion", "Horse", "Unicorn", "Pig", "Elephant"];
        let mut app = sample();
        app.tell(Update::Verify(Some(VerifyState::Emojis(
            names
                .iter()
                .map(|name| ("*".to_owned(), (*name).to_owned()))
                .collect(),
        ))));
        for height in [12, 14, 24] {
            let screen = render_to_text(&mut app, 100, height);
            for name in names {
                assert!(screen.contains(name), "{height} rows, {name}: {screen}");
            }
            assert!(screen.contains("They match"), "{screen}");
        }
    }

    #[test]
    fn they_match_is_offered_and_taken_only_with_all_seven_emoji_shown_whole() {
        use crossterm::event::{KeyCode, KeyEvent};
        let names = ["Dog", "Cat", "Lion", "Horse", "Unicorn", "Pig", "Elephant"];
        let confirms =
            |commands: &[Command]| matches!(commands, [Command::Verify(VerifyInput::Confirm)]);
        let mut offered = 0;
        for width in [100, 60, 40, 34, 30] {
            for height in 3..=20 {
                let mut app = sample();
                app.tell(Update::Verify(Some(VerifyState::Emojis(
                    names
                        .iter()
                        .map(|name| ("*".to_owned(), (*name).to_owned()))
                        .collect(),
                ))));
                let screen = render_to_text(&mut app, width, height);
                let offers = screen.contains("They match");
                if offers {
                    offered += 1;
                    for name in names {
                        assert!(
                            screen.contains(&format!("*  {name}")),
                            "{width}x{height}, {name}: {screen}"
                        );
                    }
                } else {
                    assert!(screen.contains("too small"), "{width}x{height}: {screen}");
                }
                // Enter confirms just when the screen offers it.
                let commands = app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
                assert_eq!(confirms(&commands), offers, "{width}x{height}: {screen}");
                // Esc always says no.
                let commands = app.on_event(Event::Key(KeyEvent::from(KeyCode::Esc)));
                assert!(
                    matches!(&commands[..], [Command::Verify(VerifyInput::Cancel)]),
                    "{width}x{height}: {commands:?}"
                );
            }
        }
        // 8 and 9 rows were the ones with the buttons over the emoji.
        assert!(offered > 20, "{offered}");
        let mut app = sample();
        app.tell(Update::Verify(Some(VerifyState::Emojis(
            names
                .iter()
                .map(|name| ("*".to_owned(), (*name).to_owned()))
                .collect(),
        ))));
        assert!(render_to_text(&mut app, 100, 9).contains("They match"));
    }

    #[test]
    fn a_dialog_the_terminal_has_no_room_for_takes_esc_only_and_says_so() {
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        // "Sign out?" of the accounts dialog.
        let mut app = sample();
        let mut second = app.state.accounts[0].clone();
        second.profile = "work".into();
        app.state.accounts.push(second);
        app.overlays.open(AccountsDialog {
            cursor: 1,
            mode: crate::app::AccountsMode::Remove,
        });
        let screen = render_to_text(&mut app, 100, 7);
        assert!(screen.contains("Terminal too small"), "{screen}");
        app.on_event(key(KeyCode::Enter));
        app.on_event(key(KeyCode::Char('y')));
        assert_eq!(app.take_account_request(), None);
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("too small"))
        );
        // Esc still backs out of it.
        app.on_event(key(KeyCode::Esc));
        assert!(matches!(
            app.overlays
                .get::<AccountsDialog>()
                .map(|dialog| &dialog.mode),
            None | Some(crate::app::AccountsMode::List)
        ));
        assert_eq!(app.notice, None);
        // The line does not outlive a dialog that closed another way
        // either (here: the other side gave the verification up).
        let mut app = sample();
        app.tell(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })));
        render_to_text(&mut app, 100, 4);
        assert!(app.overlay_unseen);
        app.on_event(key(KeyCode::Enter));
        assert!(app.notice.is_some());
        app.tell(Update::Verify(None));
        let screen = render_to_text(&mut app, 100, 4);
        assert!(!screen.contains("too small"), "{screen}");
        assert_eq!(app.notice, None);

        // Large enough again: the answer counts.
        let mut app = sample();
        let mut second = app.state.accounts[0].clone();
        second.profile = "work".into();
        app.state.accounts.push(second);
        app.overlays.open(AccountsDialog {
            cursor: 1,
            mode: crate::app::AccountsMode::Remove,
        });
        render_to_text(&mut app, 30, 24);
        app.on_event(key(KeyCode::Enter));
        assert_eq!(app.take_account_request(), None);
        render_to_text(&mut app, 100, 24);
        app.on_event(key(KeyCode::Enter));
        assert!(app.take_account_request().is_some());

        // The recovery key and the identity reset.
        let mut app = sample();
        app.tell(Update::RecoveryKey("EsTc 1234".into()));
        render_to_text(&mut app, 100, 6);
        app.on_event(key(KeyCode::Enter));
        assert!(app.overlays.is_open::<RecoveryKey>());
        let mut app = sample();
        let mut prompt = crate::input::Input::default();
        prompt.set("password");
        app.overlays.open(ResetPrompt(prompt, 0));
        render_to_text(&mut app, 31, 20);
        assert!(app.on_event(key(KeyCode::Enter)).is_empty());
        assert!(app.overlays.is_open::<ResetPrompt>());
        app.on_event(key(KeyCode::Esc));
        assert!(!app.overlays.is_open::<ResetPrompt>());
    }

    #[test]
    fn a_dialog_cut_above_what_it_asks_about_answers_only_esc() {
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let sizes = || (6..=24u16).flat_map(|height| [(100, height), (40, height)]);

        // The identity reset: Enter resets only where the password's
        // field and the warning above it were drawn.
        for (width, height) in sizes() {
            let mut app = sample();
            let mut prompt = crate::input::Input::default();
            prompt.set("password");
            app.overlays.open(ResetPrompt(prompt, 0));
            let screen = render_to_text(&mut app, width, height);
            let shown = screen.contains("••••••••")
                && screen.contains("Enter reset")
                && screen.contains("is left.");
            assert_eq!(app.overlay_unseen, !shown, "{width}x{height}\n{screen}");
            let reset = !app.on_event(key(KeyCode::Enter)).is_empty();
            assert_eq!(reset, shown, "{width}x{height}\n{screen}");
        }

        // The recovery key, shown only now: whole, or not at all.
        let recovery = "EsTc 1234 abcd EFGH 5678 ijkl MNOP 9012 qrst UVWX 3456 yzab";
        for (width, height) in sizes() {
            let mut app = sample();
            app.tell(Update::RecoveryKey(recovery.into()));
            let screen = render_to_text(&mut app, width, height);
            let whole = recovery.split(' ').all(|group| screen.contains(group));
            assert_eq!(app.overlay_unseen, !whole, "{width}x{height}\n{screen}");
            if whole {
                assert!(screen.contains("Esc close"), "{width}x{height}\n{screen}");
            }
        }

        // The form for one more account: Enter signs in with all four
        // fields, which are to be seen.
        for (width, height) in sizes() {
            let mut app = sample();
            app.overlays.open(AccountsDialog {
                cursor: 0,
                mode: crate::app::AccountsMode::Add(Box::default()),
            });
            let screen = render_to_text(&mut app, width, height);
            let shown = ["Server", "User", "Password", "Name", "Enter  sign in"]
                .iter()
                .all(|label| screen.contains(label));
            assert_eq!(app.overlay_unseen, !shown, "{width}x{height}\n{screen}");
        }
    }

    #[test]
    fn the_conversation_is_laid_out_again_only_when_something_it_shows_changed() {
        let mut app = sample();
        app.keeps_layout = true;
        app.state.open_room = Some("!lunch".into());
        let timeline = |texts: &[&str]| Update::Timeline {
            room: "!lunch".into(),
            items: texts
                .iter()
                .enumerate()
                .map(|(index, text)| message(&format!("m{index}"), "Amy", text, 1_000))
                .collect(),
        };
        app.tell(timeline(&["first words"]));
        assert!(render_to_text(&mut app, 100, 24).contains("first words"));
        let laid_out = |app: &App| std::rc::Rc::as_ptr(&app.laid_out.as_ref().unwrap().1);
        let before = laid_out(&app);
        // Typing and the mouse are no reason.
        app.focus = Focus::Composer;
        for c in "hello".chars() {
            app.on_event(Event::Key(crossterm::event::KeyEvent::from(
                crossterm::event::KeyCode::Char(c),
            )));
        }
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("hello") && screen.contains("first words"),
            "{screen}"
        );
        assert_eq!(laid_out(&app), before);
        // A change of the messages, the width or the selection is.
        app.tell(timeline(&["other words"]));
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("other words") && !screen.contains("first words"),
            "{screen}"
        );
        let before = laid_out(&app);
        render_to_text(&mut app, 80, 24);
        assert_ne!(laid_out(&app), before);
        let before = laid_out(&app);
        app.selected = Some("m0".into());
        render_to_text(&mut app, 80, 24);
        assert_ne!(laid_out(&app), before);
    }

    #[test]
    fn the_start_screen_shows_the_moth_in_one_piece() {
        for row in MOTH {
            assert_eq!(row.chars().count(), MOTH_WIDTH, "{row:?}");
            // Mirrored: what leans left on one side leans right on the other.
            let mirrored: String = row
                .chars()
                .rev()
                .map(|c| match c {
                    '/' => '\\',
                    '\\' => '/',
                    '(' => ')',
                    ')' => '(',
                    '`' => '\'',
                    '\'' => '`',
                    other => other,
                })
                .collect();
            if !row.contains(" ) ") {
                assert_eq!(mirrored, row);
            }
        }
        // With pictures off, the text moth stands in for the logo.
        let mut app = sample();
        app.pictures.graphics = crate::app::Graphics::Off;
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains(r"( ◆ )   \_ |=| _/   ( ◆ )"), "{screen}");
        assert!(screen.contains("m o t h r i x"), "{screen}");
    }

    #[test]
    fn the_start_screen_shows_the_logo_as_a_picture() {
        let mut app = sample();
        assert_eq!(app.pictures.graphics, crate::app::Graphics::Blocks);
        let screen = render_to_text(&mut app, 100, 40);
        assert!(screen.contains('▀'), "{screen}");
        assert!(!screen.contains("|=|"), "no text moth as well: {screen}");
        assert!(screen.contains("m o t h r i x"), "{screen}");
        // Too low for the picture: the text moth if it fits, or none.
        let screen = render_to_text(&mut app, 100, 16);
        assert!(!screen.contains('▀'), "{screen}");
        assert!(screen.contains("m o t h r i x"), "{screen}");
    }

    #[test]
    fn a_link_preview_shows_under_the_message() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.state.link_previews.insert(
            "https://food.example/menu".into(),
            ("This week's menu".into(), "Soup, noodles, cake".into()),
        );
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message("m1", "Amy", "see https://food.example/menu", 1_000)],
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("▎ This week's menu"), "{screen}");
        assert!(screen.contains("▎ Soup, noodles, cake"), "{screen}");
        let commands = click(&mut app, "This week's menu", &screen);
        assert!(
            matches!(&commands[..], [Command::OpenLink(_)]),
            "{commands:?}"
        );
    }

    #[test]
    fn the_spelling_languages_show_what_is_installed_and_a_click_ticks_one() {
        let mut app = sample();
        app.dictionary_dirs = Vec::new();
        app.state.prefs.spell_languages = vec!["en_US".into()];
        app.overlays
            .open(SpellLanguages::new(&["en_US".into()], &[]));
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("Spelling languages"), "{screen}");
        assert!(screen.contains("[x] en_US   English (US)"), "{screen}");
        assert!(screen.contains("installed"), "{screen}");
        assert!(screen.contains("[ ] de_DE   German (Germany)"), "{screen}");
        assert!(screen.contains("d downloads"), "{screen}");
        assert!(screen.contains("Space choose"), "{screen}");
        click(&mut app, "[ ] de_DE", &screen);
        assert_eq!(app.state.prefs.spell_languages, ["en_US", "de_DE"]);
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("[x] de_DE"), "{screen}");
        assert!(screen.contains("downloading…"), "{screen}");
    }

    #[test]
    fn part_of_a_message_is_copied_by_dragging_double_clicking_or_keys() {
        use crate::app::Effect;
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message("m1", "Amy", "pick the green curry today", 1_000)],
        });
        let screen = render_to_text(&mut app, 100, 24);
        let (row, line) = screen
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains("green curry"))
            .expect("the message");
        let column = |word: &str| line[..line.find(word).expect("word")].width() as u16;
        let mouse = |kind, column: u16| {
            Event::Mouse(MouseEvent {
                kind,
                column,
                row: row as u16,
                modifiers: KeyModifiers::NONE,
            })
        };
        let copied = |app: &mut App| -> Vec<String> {
            app.take_effects()
                .into_iter()
                .filter_map(|effect| match effect {
                    Effect::Copy(text) => Some(text),
                    _ => None,
                })
                .collect()
        };

        // Dragging from "green" to the end of "curry" marks it, letting go copies.
        app.on_event(mouse(
            MouseEventKind::Down(MouseButton::Left),
            column("green"),
        ));
        app.on_event(mouse(
            MouseEventKind::Drag(MouseButton::Left),
            column("y today"),
        ));
        render_to_text(&mut app, 100, 24);
        app.on_event(mouse(
            MouseEventKind::Up(MouseButton::Left),
            column("y today"),
        ));
        assert_eq!(copied(&mut app), ["green curry"]);
        assert_eq!(app.notice.as_deref(), Some("Copied: green curry"));

        // A double-click on a word copies the word.
        app.selected = None;
        for _ in 0..2 {
            app.on_event(mouse(
                MouseEventKind::Down(MouseButton::Left),
                column("today") + 2,
            ));
            app.on_event(mouse(
                MouseEventKind::Up(MouseButton::Left),
                column("today") + 2,
            ));
        }
        assert_eq!(copied(&mut app), ["today"]);

        // With keys: v on the selected message, to "green", Shift+Ctrl+→, Enter.
        app.selected = None;
        app.focus = Focus::Composer;
        let press = |app: &mut App, code, modifiers| {
            app.on_event(Event::Key(KeyEvent::new(code, modifiers)));
        };
        press(&mut app, KeyCode::Up, KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('v'), KeyModifiers::NONE);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("Copy part"), "{screen}");
        assert!(screen.contains("Enter copy"), "{screen}");
        press(&mut app, KeyCode::Char('w'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Char('w'), KeyModifiers::NONE);
        press(&mut app, KeyCode::Right, KeyModifiers::NONE);
        press(
            &mut app,
            KeyCode::Right,
            KeyModifiers::SHIFT | KeyModifiers::CONTROL,
        );
        press(&mut app, KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(copied(&mut app), ["green"]);
        assert!(app.overlays.is_empty());
    }

    #[test]
    fn links_in_messages_open_on_a_click() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message(
                "m1",
                "Amy",
                "menu: [this week](https://food.example/menu) or https://other.example/x",
                1_000,
            )],
        });
        let screen = render_to_text(&mut app, 110, 24);
        assert!(
            screen.contains("menu: this week (food.example) or https://other.example/x"),
            "{screen}"
        );
        let commands = click(&mut app, "this week", &screen);
        assert!(
            matches!(&commands[..], [Command::OpenLink(a)] if a == "https://food.example/menu"),
            "{commands:?}"
        );
        let commands = click(&mut app, "https://other", &screen);
        assert!(
            matches!(&commands[..], [Command::OpenLink(a)] if a == "https://other.example/x"),
            "{commands:?}"
        );
    }

    #[test]
    fn a_thread_shows_under_its_first_message_and_a_click_opens_it() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        let mut root = message("root", "Amy", "Where do we eat?", 1_000);
        root.thread = Some((2, Some(("Ben".into(), "The noodle place".into()))));
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![root],
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("↳ 2 replies · Ben: The noodle place"),
            "{screen}"
        );

        let commands = click(&mut app, "↳ 2 replies", &screen);
        assert!(
            matches!(&commands[..], [Command::OpenThread { event_id }] if event_id == "$root"),
            "{commands:?}"
        );
        // The room's conversation no longer belongs on screen; the thread does.
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message("other", "Amy", "not in the thread", 2_000)],
        });
        app.tell(Update::Thread {
            room: "!lunch".into(),
            root: "$root".into(),
            items: vec![
                message("root", "Amy", "Where do we eat?", 1_000),
                message("r1", "Ben", "The noodle place", 1_500),
            ],
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("← Thread in Lunch Club"), "{screen}");
        assert!(screen.contains("Reply in thread"), "{screen}");
        assert!(screen.contains("The noodle place"), "{screen}");
        assert!(!screen.contains("not in the thread"), "{screen}");

        // The title leads back.
        let commands = click(&mut app, "← Thread in", &screen);
        assert!(
            matches!(&commands[..], [Command::CloseThread]),
            "{commands:?}"
        );
        assert_eq!(app.state.open_thread, None);
    }

    #[test]
    fn a_click_on_a_quote_goes_to_the_message_it_quotes() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        let mut answer = message("answer", "Ben", "Noodles!", 2_000);
        answer.reply = Some(("Amy".into(), "Where do we eat?".into()));
        answer.reply_to = "$older".into();
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message("root", "Amy", "Something else", 1_000), answer],
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("┃ Amy: Where do we eat?"), "{screen}");
        // Not loaded: asked for.
        let commands = click(&mut app, "Amy: Where do we eat?", &screen);
        assert!(
            matches!(&commands[..], [Command::Reveal { event_id, .. }] if event_id == "$older"),
            "{commands:?}"
        );
    }

    #[test]
    fn several_accounts_show_tabs_and_a_line_per_account() {
        let mut app = sample();
        let mut work = app.state.accounts[0].clone();
        work.profile = "work".into();
        work.label = "work".into();
        work.sync = SyncStatus::Connecting;
        app.state.accounts.push(work);
        let mut rooms = app.state.rooms.clone();
        rooms.push(RoomEntry {
            id: "work/!standup".into(),
            name: "Standup".into(),
            account: 1,
            unread: 4,
            ..RoomEntry::default()
        });
        app.tell(Update::Rooms(rooms));

        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains(" all  default  work "), "{screen}");
        assert!(screen.contains("▾ default ─"), "{screen}");
        assert!(screen.contains("▾ work ○ ─"), "{screen}");
        assert!(screen.contains("Standup"), "{screen}");

        // Clicking the "work" tab leaves only its rooms.
        let tab = app
            .hits
            .iter()
            .find(|hit| hit.action == HitAction::AccountTab(Some(1)))
            .expect("a tab for the second account")
            .rect;
        app.on_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: tab.x + 1,
            row: tab.y,
            modifiers: KeyModifiers::NONE,
        }));
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("Standup"), "{screen}");
        assert!(!screen.contains("Lunch Club"), "{screen}");
        assert!(!screen.contains("▾ work"), "{screen}");
    }

    #[test]
    fn the_unread_button_narrows_the_list_to_unread_chats() {
        let mut app = sample();
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("○ unread"), "{screen}");
        assert!(screen.contains("Dev Chat"), "{screen}");
        click(&mut app, "○ unread", &screen);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("● unread"), "{screen}");
        assert!(screen.contains("▾ UNREAD"), "{screen}");
        // Lunch Club (3 unread) and Amy (a mention) stay; Dev Chat goes.
        assert!(
            screen.contains("Lunch Club") && screen.contains("Amy Winter"),
            "{screen}"
        );
        assert!(!screen.contains("Dev Chat"), "{screen}");
    }

    #[test]
    fn a_pass_through_unread_chats_shows_in_the_status_line_while_nothing_else_is_said() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        let last_line = |app: &mut App| {
            let screen = render_to_text(app, 120, 24);
            screen.lines().last().unwrap_or_default().to_owned()
        };
        assert!(!last_line(&mut app).contains(" of "));
        app.focus = Focus::Composer;
        app.composer.set("/catchup default");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        // The first of its two unread chats is open; the other is named.
        let line = last_line(&mut app);
        assert!(
            line.contains("default: 1 of 2 · Alt+N next: Amy Winter"),
            "{line}"
        );
        // A notice is said in its place, and the pass again after it.
        app.notice = Some("Copied.".into());
        let line = last_line(&mut app);
        assert!(
            line.contains("Copied.") && !line.contains("1 of 2"),
            "{line}"
        );
        app.notice = None;
        app.composer.set("/catchup stop");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let line = last_line(&mut app);
        assert!(
            line.contains("Stopped catching up with default at 1 of 2."),
            "{line}"
        );
    }

    #[test]
    fn the_section_dialog_scrolls_to_the_row_its_keys_act_on() {
        let mut app = sample();
        for n in 0..30 {
            app.assign_section(&RoomKey::from("!dev"), Some(&format!("Section {n:02}")));
        }
        app.open_section_manager(0);
        // Up from the first wraps to the last: it is drawn.
        app.on_event(crossterm::event::Event::Key(
            crossterm::event::KeyCode::Up.into(),
        ));
        let screen = render_to_text(&mut app, 100, 24);
        let last = app.state.sections.last().unwrap().name.clone();
        assert!(screen.contains(&last), "{screen}");
        assert!(screen.contains("↑↓"), "the help stays: {screen}");
    }

    #[test]
    fn a_section_marked_in_its_dialog_stays_in_the_unread_view() {
        let mut app = sample();
        app.state.prefs.mixed_list = true;
        app.assign_section(&RoomKey::from("!dev"), Some("Work"));
        app.open_section_manager(0);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("○ in unread"), "{screen}");
        click(&mut app, "○ in unread", &screen);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("● in unread"), "{screen}");
        assert_eq!(app.state.prefs.unread_sections, ["Work"]);

        app.overlays.close::<SectionManager>();
        app.toggle_unread_only();
        let screen = render_to_text(&mut app, 100, 24);
        // Dev Chat has nothing unread, and stays with its section.
        assert!(screen.contains("▾ Work"), "{screen}");
        assert!(screen.contains("Dev Chat"), "{screen}");
        assert!(screen.contains("▾ UNREAD"), "{screen}");
    }

    #[test]
    fn deleting_a_section_with_chats_asks_first_and_a_second_click_removes_it() {
        let mut app = sample();
        app.assign_section(&RoomKey::from("!dev"), Some("Work"));
        app.assign_section(&RoomKey::from("!lunch"), Some("Work/Clients"));
        app.open_section_manager(0);
        let screen = render_to_text(&mut app, 100, 24);
        click(&mut app, "delete", &screen);
        assert_eq!(app.state.sections.len(), 2, "asked first");
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("Remove \"Work\" and its subsection?"),
            "{screen}"
        );
        assert!(screen.contains("Their 2 chats go back to the"), "{screen}");
        assert!(screen.contains("general list."), "{screen}");
        assert!(screen.contains("d or y remove it"), "{screen}");
        // Another row's button takes the question back.
        app.on_hit(
            HitAction::SectionEdit(SectionEdit::Select(1)),
            &mut Vec::new(),
        );
        let screen = render_to_text(&mut app, 100, 24);
        assert!(!screen.contains("Remove \"Work\""), "{screen}");
        assert_eq!(app.state.sections.len(), 2);
        // Asked again, and answered by the same button.
        app.on_hit(
            HitAction::SectionEdit(SectionEdit::Select(0)),
            &mut Vec::new(),
        );
        let screen = render_to_text(&mut app, 100, 24);
        click(&mut app, "delete", &screen);
        let screen = render_to_text(&mut app, 100, 24);
        click(&mut app, "delete", &screen);
        assert!(app.state.sections.is_empty());
        assert!(!app.overlays.is_open::<SectionManager>());
    }

    #[test]
    fn a_subsection_is_in_the_unread_view_with_its_parent_and_moves_among_its_siblings() {
        let mut app = sample();
        app.state.prefs.mixed_list = true;
        app.assign_section(&RoomKey::from("!dev"), Some("Work"));
        app.assign_section(&RoomKey::from("!lunch"), Some("Work/Clients"));
        app.state.keep_section_unread("Work", true);
        app.open_section_manager(1);
        let screen = render_to_text(&mut app, 100, 24);
        let clients = screen
            .lines()
            .find(|line| line.contains("└ Clients"))
            .unwrap();
        // Marked, as its parent is, and nothing to change by itself.
        assert!(clients.contains("● in unread"), "{screen}");
        app.edit_section(SectionEdit::Unread(1));
        assert_eq!(app.state.prefs.unread_sections, ["Work"]);
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|it| it.contains("with its parent"))
        );
        // The only subsection moves neither way: its ↑ and ↓ are no
        // buttons.
        let moves = app
            .hits
            .iter()
            .filter(|hit| {
                matches!(
                    hit.action,
                    HitAction::SectionEdit(SectionEdit::Up(1) | SectionEdit::Down(1))
                )
            })
            .count();
        assert_eq!(moves, 0);
    }

    #[test]
    fn clicking_a_section_header_folds_it_for_its_account_only() {
        let mut app = sample();
        let mut work = app.state.accounts[0].clone();
        work.profile = "work".into();
        work.label = "work".into();
        app.state.accounts.push(work);
        let mut rooms = app.state.rooms.clone();
        rooms.push(RoomEntry {
            id: "work/!standup".into(),
            name: "Standup".into(),
            account: 1,
            ..RoomEntry::default()
        });
        app.tell(Update::Rooms(rooms));
        let screen = render_to_text(&mut app, 100, 24);
        // The second "ROOMS" header on screen is the one under "work".
        let header = app
            .hits
            .iter()
            .filter(|hit| matches!(&hit.action, HitAction::ToggleSection(key) if key.ends_with("ROOMS")))
            .map(|hit| hit.rect)
            .next_back()
            .expect("a ROOMS header");
        app.on_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: header.x + 2,
            row: header.y,
            modifiers: KeyModifiers::NONE,
        }));
        let after = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("Standup") && !after.contains("Standup"),
            "{after}"
        );
        assert!(after.contains("Lunch Club"), "{after}");
    }

    fn message(key: &str, sender: &str, body: &str, ts_ms: u64) -> Item {
        Item {
            key: key.into(),
            event_id: format!("${key}"),
            sender_id: format!("@{}:example.org", sender.to_lowercase()),
            sender_name: sender.into(),
            body: body.into(),
            ts_ms,
            ..Item::default()
        }
    }

    fn poll_item() -> Item {
        let answer = |id: &str, text: &str, voters: &[&str], mine: bool| PollAnswer {
            id: id.into(),
            text: text.into(),
            voters: voters.iter().map(|v| (*v).to_owned()).collect(),
            self_voted: mine,
            is_winner: false,
        };
        Item {
            kind: ItemKind::Poll(Poll {
                question: "Where should we go for lunch?".into(),
                max_selections: 1,
                is_ended: false,
                results_visible: true,
                voter_count: 4,
                answers: vec![
                    answer("a", "Pizza", &["Amy Winter", "Ben Okafor", "Dan"], false),
                    answer("b", "Sushi", &["me"], true),
                ],
                format: Default::default(),
            }),
            ..message("poll", "Amy", "Where should we go for lunch?", 2_000)
        }
    }

    fn open_lunch(app: &mut App) {
        app.state.open_room = Some("!lunch".into());
        let mut mine = message("4", "Me", "my own message", 800_000);
        mine.is_own = true;
        mine.can_edit = true;
        mine.can_delete = true;
        mine.reactions = vec![Reaction {
            key: "👍".into(),
            count: 2,
            mine: false,
            ..Default::default()
        }];
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![
                message("1", "Amy", "Hi all, quick poll about lunch", 1_000),
                message("2", "Amy", "second message, same group", 1_500),
                poll_item(),
                message("3", "Ben", "Pizza it is", 400_000),
                mine,
            ],
        });
    }

    #[test]
    fn sidebar_lists_rooms_and_people_with_unread_badges() {
        let mut app = sample();
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("ROOMS"), "{screen}");
        assert!(screen.contains("PEOPLE"), "{screen}");
        let lunch = screen
            .lines()
            .find(|line| line.contains("# Lunch Club"))
            .expect("lunch row");
        assert!(lunch.contains(" 3 "), "{lunch}");
        let amy = screen
            .lines()
            .find(|line| line.contains("@ Amy Winter"))
            .expect("amy row");
        assert!(amy.contains("@1"), "{amy}");
        assert!(screen.contains("Pick a room on the left"), "{screen}");
        assert!(screen.contains("online"), "{screen}");
        assert!(screen.contains("sort: recent"), "{screen}");
    }

    #[test]
    fn pinned_rooms_show_in_their_own_section() {
        let mut app = sample();
        app.state.rooms[2].favourite = true;
        let screen = render_to_text(&mut app, 100, 24);
        let pinned = screen
            .lines()
            .position(|line| line.contains("PINNED"))
            .expect("pinned");
        let amy = screen
            .lines()
            .position(|line| line.contains("@ Amy Winter"))
            .expect("amy");
        let rooms = screen
            .lines()
            .position(|line| line.contains("ROOMS"))
            .expect("rooms");
        assert!(pinned < amy && amy < rooms, "{screen}");
        assert!(!screen.contains("PEOPLE"), "{screen}");
    }

    #[test]
    fn timeline_groups_messages_and_shows_who_voted_for_what() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("Lunch Club"), "{screen}");
        assert!(screen.contains("Where we eat"), "{screen}");
        // One header for Amy's two consecutive messages and her poll.
        assert_eq!(screen.matches("Amy  ").count(), 1, "{screen}");
        assert!(screen.contains("second message, same group"), "{screen}");
        assert!(
            screen.contains("▍ Where should we go for lunch?"),
            "{screen}"
        );
        let pizza = screen
            .lines()
            .find(|line| line.contains("○ Pizza"))
            .expect("pizza row");
        assert!(pizza.contains("3 · 75%"), "{pizza}");
        assert!(screen.contains("Amy Winter, Ben Okafor, Dan"), "{screen}");
        let sushi = screen
            .lines()
            .find(|line| line.contains("● Sushi"))
            .expect("sushi row");
        assert!(sushi.contains("1 · 25%"), "{sushi}");
        assert!(screen.contains("Votes: 4"), "{screen}");
        // Not our poll, so no button to end it.
        assert!(!screen.contains("End poll"), "{screen}");
    }

    fn click_at(app: &mut App, needle: &str, screen: &str, button: MouseButton) -> Vec<Command> {
        let (row, line) = screen
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle:?} not on screen:\n{screen}"));
        // Byte offset → cell column, counting double-width characters.
        let column = line[..line.find(needle).expect("needle")].width();
        // Pressed and let go: a press on a message's text acts when let go.
        let mut commands = Vec::new();
        for kind in [MouseEventKind::Down(button), MouseEventKind::Up(button)] {
            commands.extend(app.on_event(Event::Mouse(MouseEvent {
                kind,
                column: column as u16,
                row: row as u16,
                modifiers: KeyModifiers::NONE,
            })));
        }
        commands
    }

    fn click(app: &mut App, needle: &str, screen: &str) -> Vec<Command> {
        click_at(app, needle, screen, MouseButton::Left)
    }

    #[test]
    fn the_room_info_beside_the_conversation_and_the_borders_by_mouse() {
        use crate::model::RoomDetails;
        let mut app = sample();
        let key = app.state.rooms[0].id.clone();
        app.state.open_room = Some(key.clone());
        let name = app.open_room_entry().unwrap().name.clone();
        let screen = render_to_text(&mut app, 160, 30);
        // A click on the room's name opens its info beside the conversation.
        click(&mut app, &format!(" {name} "), &screen);
        assert!(app.state.prefs.info_panel && app.focus == Focus::Panel);
        app.tell(Update::RoomDetails(RoomDetails {
            room: key.clone(),
            name: "Lunch".into(),
            topic: "Where we eat".into(),
            ..RoomDetails::default()
        }));
        let screen = render_to_text(&mut app, 160, 30);
        assert!(screen.contains("Where we eat"), "{screen}");
        // Its buttons go on as many rows as they need.
        assert!(
            screen.contains("s  settings") && screen.contains("L  leave"),
            "{screen}"
        );
        // Its settings, a label over its value where it is narrow.
        click(&mut app, "s  settings", &screen);
        let screen = render_to_text(&mut app, 160, 30);
        assert!(screen.contains("Room settings"), "{screen}");
        let lines: Vec<&str> = screen.lines().collect();
        let at = lines
            .iter()
            .position(|line| line.contains("Who may join"))
            .expect("the first row");
        assert!(lines[at + 1].contains("only who is invited"), "{screen}");
        click(&mut app, "Esc  back", &screen);
        assert!(app.panel.as_ref().unwrap().settings.is_none());

        // The room list's border, dragged to column 40, and the panel's.
        let drag = |app: &mut App, from: u16, to: u16| {
            for (kind, column) in [
                (MouseEventKind::Down(MouseButton::Left), from),
                (MouseEventKind::Drag(MouseButton::Left), to),
                (MouseEventKind::Up(MouseButton::Left), to),
            ] {
                app.on_event(Event::Mouse(MouseEvent {
                    kind,
                    column,
                    row: 10,
                    modifiers: KeyModifiers::NONE,
                }));
            }
        };
        render_to_text(&mut app, 160, 30);
        drag(&mut app, 31, 40);
        assert_eq!(app.state.prefs.room_list_width, 41);
        render_to_text(&mut app, 160, 30);
        drag(&mut app, 160 - 44, 160 - 50);
        assert_eq!(app.state.prefs.info_panel_width, 50);
        // A click on the name again closes it.
        let screen = render_to_text(&mut app, 160, 30);
        click(&mut app, &format!(" {name} "), &screen);
        assert!(!app.state.prefs.info_panel && app.panel.is_none());
    }

    #[test]
    fn room_settings_and_roles_show_and_a_click_chooses_and_sets() {
        use crate::model::{RoomDetails, RoomMember};
        use crate::room_settings::{Level, Permission, RoomSettings};
        let mut app = sample();
        let room = app.state.rooms[0].id.clone();
        let mut commands = Vec::new();
        app.open_room_info(room.clone(), &mut commands);
        let me = app.own_user_in(&room);
        let member = |id: &str, name: &str, level: i64, banned: bool| RoomMember {
            user_id: id.into(),
            name: name.into(),
            level,
            banned,
            ..RoomMember::default()
        };
        app.tell(Update::RoomDetails(RoomDetails {
            room: room.clone(),
            name: "Lunch".into(),
            members: vec![
                member(&me, "Me", 100, false),
                member("@amy:x", "Amy", 50, false),
                member("@eve:x", "Eve", 0, true),
            ],
            can_ban: true,
            can_kick: true,
            settings: RoomSettings {
                own_level: 100,
                levels: Permission::ALL
                    .into_iter()
                    .map(|permission| Level {
                        permission,
                        level: if matches!(permission, Permission::Send | Permission::UsersDefault)
                        {
                            0
                        } else {
                            100
                        },
                    })
                    .collect(),
                ..RoomSettings::default()
            },
            ..RoomDetails::default()
        }));
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("moderator"), "{screen}");
        assert!(screen.contains("banned"), "{screen}");
        assert!(
            screen.contains("r  role") && screen.contains("s  settings"),
            "{screen}"
        );
        // On ourselves: no chat, verification, removal or ban (core's
        // `member::offered`); on Amy, below us, all of them.
        assert!(
            !screen.contains("m  chat") && !screen.contains("x  remove"),
            "{screen}"
        );
        app.on_event(Event::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Down,
            KeyModifiers::NONE,
        )));
        let screen = render_to_text(&mut app, 100, 30);
        assert!(
            screen.contains("m  chat") && screen.contains("x  remove") && screen.contains("b  ban"),
            "{screen}"
        );
        // On the banned one: let back instead of remove and ban.
        click(&mut app, "Eve", &screen);
        let screen = render_to_text(&mut app, 100, 30);
        assert!(
            screen.contains("u  let back") && !screen.contains("b  ban"),
            "{screen}"
        );
        let commands = click(&mut app, "u  let back", &screen);
        assert!(
            matches!(&commands[..], [Command::Unban { .. }]),
            "{commands:?}"
        );

        click(&mut app, "s  settings", &screen);
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("Room settings"), "{screen}");
        assert!(screen.contains("only who is invited"), "{screen}");
        assert!(
            screen.contains("Write messages") && screen.contains("everyone"),
            "{screen}"
        );
        assert!(
            screen.contains("Ban people") && screen.contains("admins"),
            "{screen}"
        );
        click(&mut app, "Write messages", &screen);
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("◂ moderators and up ▸"), "{screen}");
        let commands = click(&mut app, "Enter  set", &screen);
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
    }

    #[test]
    fn an_edited_message_shows_its_versions() {
        let mut app = sample();
        app.overlays.open(crate::app::EditHistory {
            event_id: "$1".into(),
            versions: Some(vec![
                crate::model::Version {
                    ts_ms: 1_700_000_000_000,
                    body: "see you at noon".into(),
                },
                crate::model::Version {
                    ts_ms: 1_700_000_060_000,
                    body: "see you at one".into(),
                },
            ]),
            scroll: 0,
        });
        let screen = render_to_text(&mut app, 100, 30);
        assert!(screen.contains("Edits"), "{screen}");
        assert!(
            screen.contains("Sent") && screen.contains("see you at noon"),
            "{screen}"
        );
        assert!(
            screen.contains("Edited (as shown)") && screen.contains("see you at one"),
            "{screen}"
        );
    }

    #[test]
    fn the_cursor_shows_on_a_section_s_header() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        app.focus = Focus::Sidebar;
        let screen = render_to_text(&mut app, 100, 24);
        assert!(!screen.contains("›▾") && !screen.contains("›▸"), "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('J'))));
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("›▾"), "{screen}");
        assert!(!screen.contains("›#") && !screen.contains("›@"), "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('z'))));
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("›▸"), "{screen}");
    }

    #[test]
    fn clicking_a_room_in_the_sidebar_opens_it() {
        let mut app = sample();
        let screen = render_to_text(&mut app, 100, 24);
        let commands = click(&mut app, "Dev Chat", &screen);
        assert!(
            matches!(&commands[..], [Command::Open(id)] if id == "!dev"),
            "{commands:?}"
        );
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn a_forward_target_clicked_after_the_room_list_moved_is_the_one_drawn() {
        let mut app = sample();
        open_lunch(&mut app);
        app.overlays.open(crate::app::Forward {
            event_id: "4".into(),
            filter: Default::default(),
            on: None,
        });
        render_to_text(&mut app, 100, 24);
        let rect = app
            .hits
            .iter()
            .find(|hit| matches!(&hit.action, HitAction::ForwardTo(room) if room == "!dev"))
            .map(|hit| hit.rect)
            .expect("Dev Chat drawn");
        // A new message reorders the room list before the click lands.
        let mut rooms = app.state.rooms.clone();
        rooms.rotate_left(1);
        app.tell(Update::Rooms(rooms));
        let commands = app.on_event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: rect.x + 2,
            row: rect.y,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(
            matches!(&commands[..], [Command::Forward { to, .. }] if *to == "!dev"),
            "{commands:?}"
        );
    }

    #[test]
    fn the_drafts_dialog_lists_where_and_shows_what_only_when_asked_and_a_click_opens_one() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        // A second account with a room of the same name as one of the
        // first's.
        let mut work = app.state.accounts[0].clone();
        work.profile = "work".into();
        work.label = "work".into();
        app.state.accounts.push(work);
        let mut rooms = app.state.rooms.clone();
        rooms.push(RoomEntry {
            id: "work/!lunch".into(),
            name: "Lunch Club".into(),
            account: 1,
            ..RoomEntry::default()
        });
        app.tell(Update::Rooms(rooms));
        let lunch = RoomKey::from("!lunch");
        let other = RoomKey::from("work/!lunch");
        app.state
            .drafts
            .keep(&lunch, Some("$one"), "pizza or pasta");
        app.state.drafts.keep(&lunch, Some("$two"), "at eight then");
        app.state.drafts.keep(&other, None, "the minutes");
        app.state.drafts.keep(&"!amy".into(), None, "secret\nplans");

        app.focus = Focus::Composer;
        app.composer.set("/drafts");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains(" Drafts "), "{screen}");
        assert!(screen.contains("@ Amy Winter · default"), "{screen}");
        assert!(
            screen.contains("# Lunch Club · default · in a thread"),
            "{screen}"
        );
        assert!(screen.contains("# Lunch Club · work"), "{screen}");
        // What was written is not shown until asked for.
        for text in ["pizza", "eight", "minutes", "secret"] {
            assert!(!screen.contains(text), "{screen}");
        }
        click(&mut app, "t show what is written", &screen);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("t hide what is written"), "{screen}");
        assert!(screen.contains("in a thread  pizza or pasta"), "{screen}");
        assert!(screen.contains("in a thread  at eight then"), "{screen}");
        assert!(screen.contains("work  the minutes"), "{screen}");
        // Its lines in one.
        assert!(screen.contains("default  secret plans"), "{screen}");

        // A click on the second thread's row opens that thread, with
        // its text and no other's.
        let commands = click(&mut app, "at eight then", &screen);
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::OpenThread { event_id }]
                    if *room == lunch && event_id == "$two"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());
        assert_eq!(app.composer.text(), "at eight then");

        // The room of the same name on the other account: its own.
        app.composer.clear();
        app.composer.set("/drafts");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 100, 24);
        // Opened anew, the dialog keeps the texts back again; the thread
        // whose box was just emptied is no draft any more.
        assert!(screen.contains("t show what is written"), "{screen}");
        assert_eq!(screen.matches("in a thread").count(), 1, "{screen}");
        let commands = click(&mut app, "# Lunch Club · work", &screen);
        assert!(
            matches!(&commands[..], [Command::Open(room)] if *room == other),
            "{commands:?}"
        );
        assert_eq!(app.composer.text(), "the minutes");
        assert_eq!(
            app.state.drafts.get(&lunch, Some("$one")),
            Some("pizza or pasta")
        );
        assert_eq!(app.state.drafts.get(&lunch, Some("$two")), None);

        // Too low for a row: it answers nothing but Esc.
        app.composer.clear();
        app.composer.set("/drafts");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        for (width, height) in (1..=12u16).flat_map(|height| [(100, height), (36, height)]) {
            render_to_text(&mut app, width, height);
        }
        render_to_text(&mut app, 100, 6);
        assert!(app.overlay_unseen);
        assert!(
            app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)))
                .is_empty()
        );
        assert!(app.overlays.is_open::<crate::app::DraftsDialog>());
    }

    #[test]
    fn a_reminder_is_made_from_a_message_listed_with_its_place_and_time_and_clicked_open() {
        use crate::reminders::Clock;
        use chrono::TimeZone as _;
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        // A Tuesday afternoon, 14:20.
        let now = chrono::FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 15, 14, 20, 0)
            .unwrap();
        app.clock = Clock::At(now);
        open_lunch(&mut app);
        let lunch = RoomKey::from("!lunch");

        // The selected message offers it; the times are core's.
        let screen = render_to_text(&mut app, 130, 34);
        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 130, 34);
        assert!(click(&mut app, "Remind me", &screen).is_empty());
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains(" Remind me "), "{screen}");
        assert!(screen.contains("1 In an hour  today 15:20"), "{screen}");
        assert!(screen.contains("2 Later today  today 17:00"), "{screen}");
        assert!(
            screen.contains("3 Tomorrow morning  tomorrow 9:00"),
            "{screen}"
        );
        assert!(screen.contains("4 Next week  Mon 9:00"), "{screen}");
        assert!(click(&mut app, "Tomorrow morning", &screen).is_empty());
        assert!(app.overlays.is_empty());
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("Reminder: tomorrow 9:00."), "{screen}");
        assert_eq!(
            app.state
                .reminders
                .get(&lunch, "$3")
                .map(|kept| kept.thread.clone()),
            Some(None)
        );

        // Others: one due in another room, one made in a thread, and
        // one of an account that does not run here.
        let secs = now.timestamp();
        app.state
            .reminders
            .set(&"!dev".into(), None, "$d", secs - 20 * 60, 1);
        app.state
            .reminders
            .set(&"!amy".into(), Some("$root"), "$t", secs + 3600, 1);
        app.state
            .reminders
            .set(&"old/!q".into(), None, "$o", secs - 3600, 1);
        app.focus = Focus::Composer;
        app.composer.set("/reminders");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains(" Reminders "), "{screen}");
        // The due ones first; no room's name where it is not listed.
        let at = |words: &str| {
            screen
                .find(words)
                .unwrap_or_else(|| panic!("{words}: {screen}"))
        };
        let rows = [
            at("# a chat · its account is not signed in here  due since 13:20"),
            at("# Dev Chat  due since 14:00"),
            at("@ Amy Winter · in a thread  today 15:20"),
            // The message of the conversation shown is loaded: its words.
            at("# Lunch Club  tomorrow 9:00  Pizza it is"),
        ];
        assert!(rows.is_sorted(), "{screen}");

        // A click puts the cursor on a row, a second one goes there.
        assert!(click(&mut app, "Dev Chat  due since", &screen).is_empty());
        assert_eq!(app.reminders_cursor(), Some(1));
        assert!(app.overlays.is_open::<crate::app::RemindersDialog>());
        let commands = click(&mut app, "Dev Chat  due since", &screen);
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == "!dev" && event_id == "$d"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());

        // The one that cannot be gone to: clicked twice, it opens
        // nothing and says why; its words under the list dismiss it.
        app.composer.set("/reminders");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 130, 34);
        assert!(click(&mut app, "# a chat", &screen).is_empty());
        assert!(app.overlays.is_open::<crate::app::RemindersDialog>());
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!dev")
        );
        let screen = render_to_text(&mut app, 130, 34);
        assert!(
            screen.contains("Not opened: its account is not signed in here."),
            "{screen}"
        );
        click(&mut app, "d dismiss", &screen);
        assert_eq!(app.state.reminders.get(&"old/!q".into(), "$o"), None);
        let screen = render_to_text(&mut app, 130, 34);
        // With it goes the line that said why it did not open.
        assert!(!screen.contains("not signed in"), "{screen}");

        // Another time for the one now under the cursor (Dev Chat's).
        click(&mut app, "r another time", &screen);
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains(" Remind me at another time "), "{screen}");
        click(&mut app, "Next week", &screen);
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("# Dev Chat  Mon 9:00"), "{screen}");
        assert!(app.overlays.is_open::<crate::app::RemindersDialog>());
    }

    #[test]
    fn another_time_is_a_line_that_says_what_core_reads_and_enter_takes_it() {
        use crate::reminders::Clock;
        use chrono::TimeZone as _;
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        // A Tuesday afternoon, 14:20.
        let now = chrono::FixedOffset::east_opt(3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 15, 14, 20, 0)
            .unwrap();
        app.clock = Clock::At(now);
        open_lunch(&mut app);
        let lunch = RoomKey::from("!lunch");
        app.remind_of("$3".into());
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("4 Next week  Mon 9:00"), "{screen}");
        assert!(screen.contains("5 Another time…"), "{screen}");
        assert!(
            screen.contains("↑↓ choose · Enter take · Esc back"),
            "{screen}"
        );
        // A click on it makes it the line to type into, which says what
        // can be typed while it is empty.
        assert!(click(&mut app, "Another time…", &screen).is_empty());
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("5 When: "), "{screen}");
        assert!(!screen.contains("Another time…"), "{screen}");
        assert!(
            screen.contains("A time (15:30), a day (fri, 24.12.) or both."),
            "{screen}"
        );
        assert!(
            screen.contains("Enter take · Esc back to the times"),
            "{screen}"
        );
        // The times offered stay above it.
        assert!(screen.contains("1 In an hour  today 15:20"), "{screen}");
        let press = |app: &mut App, text: &str| {
            for c in text.chars() {
                app.on_event(Event::Key(KeyEvent::from(KeyCode::Char(c))));
            }
        };
        // Half a date is not read yet, and why is said under the line,
        // on as many rows as the sentence takes.
        press(&mut app, "24.12. 1");
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("5 When: 24.12. 1"), "{screen}");
        assert!(
            screen.contains("Not read as a time. Type one like 15:30,"),
            "{screen}"
        );
        assert!(screen.contains("24.12. 15:30."), "{screen}");
        // Read: the day and time in core's words.
        press(&mut app, "5:30");
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains("5 When: 24.12. 15:30"), "{screen}");
        assert!(screen.contains("Thu 24 Dec, 15:30"), "{screen}");
        assert!(!screen.contains("Not read"), "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        assert!(app.overlays.is_empty());
        let screen = render_to_text(&mut app, 130, 34);
        assert!(
            screen.contains("Reminder: Thu 24 Dec, 15:30. /reminders lists them."),
            "{screen}"
        );
        assert_eq!(
            app.state.reminders.get(&lunch, "$3").map(|kept| kept.due),
            Some(now.timestamp() + 9 * 24 * 3600 + 70 * 60)
        );

        // From the list: the same line, and the list shows the new time.
        app.focus = Focus::Composer;
        app.composer.set("/reminders");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 130, 34);
        click(&mut app, "r another time", &screen);
        let screen = render_to_text(&mut app, 130, 34);
        click(&mut app, "Another time…", &screen);
        press(&mut app, "30.2.");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains(" Remind me at another time "), "{screen}");
        assert!(
            screen.contains("No such day: 30.2. Type a date like"),
            "{screen}"
        );
        for _ in 0..5 {
            app.on_event(Event::Key(KeyEvent::from(KeyCode::Backspace)));
        }
        press(&mut app, "tomorrow");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        let screen = render_to_text(&mut app, 130, 34);
        assert!(screen.contains(" Reminders "), "{screen}");
        assert!(screen.contains("# Lunch Club  tomorrow 9:00"), "{screen}");
    }

    #[test]
    fn a_terminal_too_low_for_the_typed_time_s_line_takes_nothing_typed() {
        use chrono::TimeZone as _;
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        // An afternoon: four times are offered, and a fifth row.
        app.clock = crate::reminders::Clock::At(
            chrono::FixedOffset::east_opt(3600)
                .unwrap()
                .with_ymd_and_hms(2026, 12, 15, 14, 20, 0)
                .unwrap(),
        );
        open_lunch(&mut app);
        app.remind_of("$3".into());
        // High enough for the times and "Another time…".
        let screen = render_to_text(&mut app, 100, 12);
        assert!(!app.overlay_unseen, "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('5'))));
        // Not for what is said under the typed line: only Esc answers,
        // and leads back to the times.
        let screen = render_to_text(&mut app, 100, 12);
        assert!(app.overlay_unseen, "{screen}");
        app.on_event(Event::Paste("tomorrow".into()));
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        assert!(app.state.reminders.is_empty());
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Esc)));
        let screen = render_to_text(&mut app, 100, 12);
        assert!(!app.overlay_unseen, "{screen}");
        assert!(screen.contains("Another time…"), "{screen}");
        // A higher terminal shows it all.
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('5'))));
        let screen = render_to_text(&mut app, 100, 16);
        assert!(!app.overlay_unseen, "{screen}");
    }

    #[test]
    fn a_terminal_too_low_for_the_times_takes_none_of_them() {
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        open_lunch(&mut app);
        app.remind_of("$3".into());
        let screen = render_to_text(&mut app, 100, 6);
        assert!(app.overlay_unseen, "{screen}");
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        assert!(app.state.reminders.is_empty());
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Esc)));
        assert!(app.overlays.is_empty());
    }

    #[test]
    fn the_polls_dialog_lists_room_account_and_question_with_its_scope_and_a_click_opens_one() {
        use crate::model::OpenPoll;
        use crossterm::event::{KeyCode, KeyEvent};
        let mut app = sample();
        app.focus = Focus::Composer;
        app.composer.set("/polls");
        let commands = app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        assert!(
            matches!(&commands[..], [Command::OpenPolls { .. }]),
            "{commands:?}"
        );
        // Until the accounts answered, it says that it looks; the scope
        // is there from the start.
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains(" Open polls "), "{screen}");
        assert!(
            screen.contains("Looking through what this device"),
            "{screen}"
        );
        assert!(
            screen.contains("Only polls this device has loaded"),
            "{screen}"
        );
        assert!(
            screen.contains("only what was decrypted here counts"),
            "{screen}"
        );

        // None: said in core's words.
        app.tell(Update::OpenPolls {
            nth: 0,
            polls: Vec::new(),
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("No open poll waits for your vote"),
            "{screen}"
        );

        let poll = |room: &str, account: &str, event_id: &str, question: &str| OpenPoll {
            room: room.into(),
            room_name: "Lunch Club".into(),
            account: account.into(),
            event_id: event_id.into(),
            ts_ms: 1,
            question: question.into(),
            answers: vec!["Pizza".into(), "Sushi".into()],
        };
        app.on_update(crate::client_state::ForFrontEnd::OpenPolls {
            polls: vec![
                poll("work/!lunch", "work", "$w", "Who brings the cake?"),
                poll("!lunch", "default", "$p", "Where do we eat?"),
            ],
            waiting: true,
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(
            screen.contains("Lunch Club · work  Who brings the cake?"),
            "{screen}"
        );
        assert!(
            screen.contains("Lunch Club · default  Where do we eat?"),
            "{screen}"
        );
        assert!(screen.contains("still looking"), "{screen}");
        assert!(
            screen.contains("Only polls this device has loaded"),
            "{screen}"
        );
        assert!(!screen.contains("No open poll"), "{screen}");

        // A click on a poll opens its room and looks for its message.
        let commands = click(&mut app, "Where do we eat?", &screen);
        assert!(
            matches!(
                &commands[..],
                [Command::Open(room), Command::Reveal { event_id, .. }]
                    if *room == "!lunch" && event_id == "$p"
            ),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());

        // Too low for a row: it answers nothing but Esc; and no size
        // makes drawing it fail.
        app.overlays.open(crate::app::PollsDialog {
            polls: vec![poll("!lunch", "", "$p", "Where do we eat?")],
            ..crate::app::PollsDialog::default()
        });
        for (width, height) in (1..=14u16).flat_map(|height| [(100, height), (36, height)]) {
            render_to_text(&mut app, width, height);
        }
        render_to_text(&mut app, 100, 6);
        assert!(app.overlay_unseen);
        assert!(
            app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)))
                .is_empty()
        );
        assert!(app.overlays.is_open::<crate::app::PollsDialog>());
        // Low, but with a row: the poll shows, less of the scope does.
        let screen = render_to_text(&mut app, 100, 10);
        assert!(!app.overlay_unseen);
        assert!(screen.contains("Lunch Club  Where do we eat?"), "{screen}");
    }

    #[test]
    fn the_settings_say_which_mothrix_this_is() {
        let mut app = sample();
        app.overlays.open(SettingsDialog::default());
        let screen = render_to_text(&mut app, 100, 40);
        assert!(
            screen.contains(&format!("mothrix {}", crate::VERSION)),
            "{screen}"
        );
        assert!(screen.contains("github.com/r1sq/mothrix"), "{screen}");
        assert!(crate::VERSION.starts_with(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn right_click_menu_pins_a_room_and_clicking_sort_cycles() {
        let mut app = sample();
        let screen = render_to_text(&mut app, 100, 24);
        assert!(click_at(&mut app, "Dev Chat", &screen, MouseButton::Right).is_empty());
        // The menu opens where the click was; its entries are clickable.
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("Move to section…"), "{screen}");
        let commands = click(&mut app, "Pin to top", &screen);
        assert!(
            matches!(&commands[..], [Command::SetFavourite { room, value: true }] if room == "!dev"),
            "{commands:?}"
        );
        let screen = render_to_text(&mut app, 100, 24);
        assert!(!screen.contains("Move to section…"), "{screen}");
        click(&mut app, "sort: recent", &screen);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("sort: name"), "{screen}");
        assert!(screen.contains("PINNED"), "{screen}");

        // A click beside the menu just closes it.
        click_at(&mut app, "Dev Chat", &screen, MouseButton::Right);
        let screen = render_to_text(&mut app, 100, 24);
        assert!(click(&mut app, "online", &screen).is_empty());
        assert!(!app.overlays.is_open::<RoomMenu>());
    }

    #[test]
    fn clicking_a_poll_answer_votes_for_it() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        let commands = click(&mut app, "Pizza", &screen);
        assert!(
            matches!(&commands[..], [Command::Vote { poll_event_id, answers, .. }] if poll_event_id == "$poll" && answers == &["a".to_owned()]),
            "{commands:?}"
        );
        assert!(app.selected.is_none(), "voting must not select the poll");
    }

    #[test]
    fn a_poll_is_voted_and_ended_with_the_keyboard() {
        use crossterm::event::{Event, KeyCode, KeyEvent};
        let mut app = sample();
        open_lunch(&mut app);
        app.state.items[2].is_own = true;
        app.selected = Some("$poll".into());
        app.focus = Focus::Timeline;
        let screen = render_to_text(&mut app, 110, 34);
        assert!(
            screen.contains("b Vote") && screen.contains("E End poll"),
            "{screen}"
        );

        // b shows the answers by number, with a mark on what was chosen.
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('b'))));
        let screen = render_to_text(&mut app, 110, 34);
        assert!(
            screen.contains("1 ○ Pizza") && screen.contains("2 ● Sushi"),
            "{screen}"
        );
        let commands = app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('1'))));
        assert!(
            matches!(&commands[..], [Command::Vote { poll_event_id, answers, .. }]
                if poll_event_id == "$poll" && answers == &["a".to_owned()]),
            "{commands:?}"
        );
        // One answer to choose: done.
        assert!(app.selected.is_none());

        // E asks first, Enter ends it.
        app.selected = Some("$poll".into());
        app.focus = Focus::Timeline;
        app.on_event(Event::Key(KeyEvent::from(KeyCode::Char('E'))));
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("End this poll for everyone?"), "{screen}");
        let commands = app.on_event(Event::Key(KeyEvent::from(KeyCode::Enter)));
        assert!(
            matches!(&commands[..], [Command::EndPoll { .. }]),
            "{commands:?}"
        );
    }

    #[test]
    fn clicking_a_message_shows_its_actions_and_the_buttons_work() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(!screen.contains("r Reply"), "{screen}");

        // Someone else's message: reply and react only.
        assert!(click(&mut app, "Pizza it is", &screen).is_empty());
        assert_eq!(app.selected.as_deref(), Some("$3"));
        let screen = render_to_text(&mut app, 110, 34);
        assert!(
            screen.contains("r Reply") && screen.contains("a React"),
            "{screen}"
        );
        assert!(
            !screen.contains("e Edit") && !screen.contains("d Delete"),
            "{screen}"
        );

        // Our own message: everything, and Delete asks first.
        click(&mut app, "my own message", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(
            screen.contains("e Edit") && screen.contains("d Delete"),
            "{screen}"
        );
        assert!(click(&mut app, "d Delete", &screen).is_empty());
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("Delete this message?"), "{screen}");
        let commands = click(&mut app, "Enter Delete", &screen);
        assert!(matches!(&commands[..], [Command::Delete { event_id }] if event_id == "$4"));
    }

    #[test]
    fn the_strip_wraps_where_its_buttons_do_not_fit_one_row() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 70, 34);
        click(&mut app, "my own message", &screen);
        let screen = render_to_text(&mut app, 70, 34);
        // Every button is there, the last one too, on rows of their own.
        for button in ["r Reply", "e Edit", "d Delete", "Esc Close"] {
            assert!(screen.contains(button), "{button}: {screen}");
        }
        let rows = |screen: &str, button: &str| {
            screen
                .lines()
                .position(|line| line.contains(button))
                .unwrap()
        };
        assert!(
            rows(&screen, "Esc Close") > rows(&screen, "r Reply"),
            "{screen}"
        );
        // And each answers its click.
        click(&mut app, "Esc Close", &screen);
        assert!(app.selected.is_none());
    }

    #[test]
    fn a_narrow_reaction_bar_keeps_more_and_back() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 80, 34);
        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 80, 34);
        click(&mut app, "a React", &screen);
        let screen = render_to_text(&mut app, 80, 34);
        assert!(
            screen.contains("0 More…") && screen.contains("Esc Back"),
            "{screen}"
        );
        click(&mut app, "0 More…", &screen);
        assert!(app.overlays.is_open::<crate::app::EmojiPicker>());
    }

    #[test]
    fn reacting_closes_the_strip() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "a React", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        let commands = click(&mut app, "2 ❤", &screen);
        assert!(
            matches!(&commands[..], [Command::React { .. }]),
            "{commands:?}"
        );
        assert!(app.selected.is_none());
        let screen = render_to_text(&mut app, 110, 34);
        assert!(!screen.contains("Esc Close"), "{screen}");
    }

    #[test]
    fn reply_button_switches_the_composer_into_reply_mode() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "r Reply", &screen);
        assert_eq!(app.focus, Focus::Composer);
        let screen = render_to_text(&mut app, 110, 34);
        // Cut to leave the buttons their room.
        assert!(
            screen.contains("Reply to Ben: P… · Esc cancels ─"),
            "{screen}"
        );
        // Clicking the title cancels the reply.
        click(&mut app, "Reply to Ben", &screen);
        assert_eq!(app.compose, Compose::Message);
    }

    #[test]
    fn emoji_row_and_existing_reactions_are_clickable() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        // Clicking an existing reaction joins it.
        let commands = click(&mut app, "👍 2", &screen);
        assert!(
            matches!(&commands[..], [Command::React { event_id, key }] if event_id == "$4" && key == "👍"),
            "{commands:?}"
        );

        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "a React", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        let commands = click(&mut app, "3 😂", &screen);
        assert!(
            matches!(&commands[..], [Command::React { event_id, key }] if event_id == "$3" && key == "😂"),
            "{commands:?}"
        );
    }

    #[test]
    fn a_selected_message_names_who_reacted_and_more_shows_all() {
        let mut app = sample();
        open_lunch(&mut app);
        let mut item = message("5", "Amy", "who is in?", 900_000);
        item.reactions = vec![
            Reaction {
                key: "👍".into(),
                count: 5,
                mine: true,
                senders: vec!["Amy".into(), "Ben".into(), "Cleo".into(), "Dan".into()],
            },
            Reaction {
                key: "❤️".into(),
                count: 1,
                mine: false,
                senders: vec!["Eve".into()],
            },
        ];
        item.read_by = vec!["Ben".into(), "Cleo".into(), "Dan".into(), "Eve".into()];
        let mut items = app.state.items.clone();
        items.push(item);
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items,
        });

        // Counts until the message is selected; "read by" is cut short.
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("👍 5"), "{screen}");
        assert!(screen.contains("✓ read by Ben, Cleo, Dan +1"), "{screen}");
        click(&mut app, "who is in?", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("👍 you, Amy, Ben +2"), "{screen}");
        assert!(screen.contains("❤️ Eve"), "{screen}");

        // A click on "+2" shows everyone, each reaction on its own line.
        let commands = click(&mut app, "+2", &screen);
        assert!(commands.is_empty(), "{commands:?}");
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("👍 you, Amy, Ben, Cleo, Dan"), "{screen}");
        assert!(screen.contains("✓ read by Ben, Cleo, Dan, Eve"), "{screen}");
        // The emoji still reacts.
        let commands = click(&mut app, "❤️", &screen);
        assert!(
            matches!(&commands[..], [Command::React { event_id, key }] if event_id == "$5" && key == "❤️"),
            "{commands:?}"
        );

        // "▴ less" folds them again, as does "x" on the selected message.
        click(&mut app, "▴ less", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("👍 you, Amy, Ben +2"), "{screen}");
        app.on_event(Event::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('x'),
            KeyModifiers::NONE,
        )));
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("👍 you, Amy, Ben, Cleo, Dan"), "{screen}");

        // As a number: one line however many read it, and nobody's name.
        app.state.prefs.read_receipts_count = true;
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("✓ read by 4 people"), "{screen}");
        assert!(!screen.contains("read by Ben"), "{screen}");
    }

    #[test]
    fn the_emoji_button_opens_the_picker_and_a_click_puts_one_in() {
        let mut app = sample();
        open_lunch(&mut app);
        app.composer.set("yum ");
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "+ emoji", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("Used often"), "{screen}");
        assert!(screen.contains("Smileys"), "{screen}");
        // The name of the emoji under the cursor.
        assert!(screen.contains("thumbs up"), "{screen}");

        for c in "pizza".chars() {
            app.on_event(Event::Key(crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Char(c),
                KeyModifiers::NONE,
            )));
        }
        let screen = render_to_text(&mut app, 110, 34);
        assert!(!screen.contains("Smileys"), "{screen}");
        let commands = click(&mut app, "🍕", &screen);
        assert!(commands.is_empty(), "{commands:?}");
        assert_eq!(app.composer.text(), "yum 🍕");
        assert!(app.overlays.is_empty());
    }

    #[test]
    fn more_on_the_reaction_bar_opens_the_picker_and_a_click_reacts() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "Pizza it is", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "a React", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "0 More…", &screen);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("React with"), "{screen}");
        // Not on the bar: the tenth of the favourites.
        let commands = click(&mut app, "🔥", &screen);
        assert!(
            matches!(&commands[..], [Command::React { event_id, key }] if event_id == "$3" && key == "🔥"),
            "{commands:?}"
        );
        assert!(app.overlays.is_empty());
        assert!(app.quick_reactions().contains(&"🔥".to_owned()));
    }

    #[test]
    fn own_open_polls_offer_end_poll_with_confirmation() {
        let mut app = sample();
        open_lunch(&mut app);
        app.state.items[2].is_own = true;
        app.state.items[2].can_delete = true;
        let screen = render_to_text(&mut app, 110, 34);
        assert!(click(&mut app, "[ End poll ]", &screen).is_empty());
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("End this poll for everyone?"), "{screen}");
        let commands = click(&mut app, "Enter End poll", &screen);
        assert!(
            matches!(&commands[..], [Command::EndPoll { poll_event_id, .. }] if poll_event_id == "$poll"),
            "{commands:?}"
        );
    }

    #[test]
    fn the_popup_on_a_low_terminal_shows_rows_around_the_selected_one() {
        use crossterm::event::{KeyCode, KeyEvent};
        let key = |code| Event::Key(KeyEvent::from(code));
        let mut app = sample();
        open_lunch(&mut app);
        app.focus = Focus::Composer;
        app.on_event(key(KeyCode::Char('/')));
        let rows = app.popup().rows;
        let (first, last) = (&rows[0].0, &rows[rows.len() - 1].0);
        // Too low for all commands: the first ones, the first selected.
        let screen = render_to_text(&mut app, 100, 16);
        assert!(!app.popup_unseen, "{screen}");
        assert!(screen.contains(first.as_str()), "{screen}");
        assert!(!screen.contains(last.as_str()), "{screen}");
        // Up goes round to the last, which comes into view, and Tab
        // takes what is seen.
        app.on_event(key(KeyCode::Up));
        let screen = render_to_text(&mut app, 100, 16);
        assert!(screen.contains(last.as_str()), "{screen}");
        assert!(!screen.contains(&format!("{first} ")), "{screen}");
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text().trim_end(), last.as_str());

        // No room for a row: no popup, and its keys do what they do
        // without it.
        app.composer.set("/");
        let screen = render_to_text(&mut app, 100, 3);
        assert!(app.popup_unseen, "{screen}");
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.mention_selected, 0);
        app.on_event(key(KeyCode::Tab));
        assert_eq!(app.composer.text(), "/");
        // Seen again, it takes them.
        app.focus = Focus::Composer;
        render_to_text(&mut app, 100, 16);
        assert!(!app.popup_unseen);
        app.on_event(key(KeyCode::Down));
        assert_eq!(app.mention_selected, 1);
    }

    #[test]
    fn file_button_opens_path_suggestions() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "+ file", &screen);
        assert_eq!(app.composer.text(), "/file ~/");
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn poll_button_fills_in_a_template() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 110, 34);
        click(&mut app, "+ poll", &screen);
        assert!(app.composer.text().starts_with("/poll "));
        assert_eq!(app.focus, Focus::Composer);
    }

    #[test]
    fn keyboard_selection_scrolls_the_message_into_view() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        let items: Vec<Item> = (0..40u64)
            .map(|n| {
                message(
                    &format!("m{n}"),
                    "Amy",
                    &format!("line number {n}"),
                    n * 400_000,
                )
            })
            .collect();
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items,
        });
        render_to_text(&mut app, 100, 20);
        app.selected = Some("$m2".into());
        app.viewport.reveal_selection();
        let screen = render_to_text(&mut app, 100, 20);
        assert!(screen.contains("line number 2"), "{screen}");
        assert!(!app.viewport.at_bottom());
    }

    #[test]
    fn pictures_are_drawn_under_their_message_once_loaded() {
        let mut app = sample();
        app.state.open_room = Some("!lunch".into());
        let mut picture = message("pic", "Amy", "[image] cat.png", 1_000);
        picture.kind = ItemKind::Media;
        picture.image = true;
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![picture],
        });
        let before = render_to_text(&mut app, 100, 24);
        assert!(
            before.contains("[image] cat.png") && !before.contains('▀'),
            "{before}"
        );

        // 4 x 4 pixels: red on top, transparent below.
        let mut pixels = vec![[255, 0, 0, 255]; 8];
        pixels.extend(vec![[0, 0, 0, 0]; 8]);
        app.tell(Update::Preview {
            event_id: "$pic".into(),
            preview: Preview {
                width: 4,
                height: 4,
                pixels,
                ..Preview::default()
            },
        });
        let after = render_to_text(&mut app, 100, 24);
        let row = after
            .lines()
            .find(|line| line.contains("▀▀▀▀"))
            .expect("picture row");
        assert!(!row.contains("▀▀▀▀▀"), "{row}");
        // The fully transparent second row draws nothing.
        assert_eq!(after.matches("▀▀▀▀").count(), 1, "{after}");
    }

    #[test]
    fn mention_popup_lists_matches_and_is_clickable() {
        let mut app = sample();
        open_lunch(&mut app);
        app.focus = Focus::Composer;
        app.tell(Update::Members {
            room: "!lunch".into(),
            members: vec![
                crate::model::Member {
                    user_id: "@amy:example.org".into(),
                    name: "Amy Winter".into(),
                },
                crate::model::Member {
                    user_id: "@ben:example.org".into(),
                    name: "Ben Okafor".into(),
                },
            ],
        });
        app.composer.set("hey @");
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("mention"), "{screen}");
        assert!(
            screen.contains("Ben Okafor") && screen.contains("@ben:example.org"),
            "{screen}"
        );
        click(&mut app, "@ben:example.org", &screen);
        assert_eq!(app.composer.text(), "hey @Ben Okafor ");
        let screen = render_to_text(&mut app, 110, 34);
        assert!(!screen.contains("mention ·"), "{screen}");
    }

    #[test]
    fn the_accounts_dialog_fits_all_its_buttons_in_80_columns() {
        let mut app = sample();
        app.open_accounts();
        let screen = render_to_text(&mut app, 80, 24);
        assert!(screen.contains("i  IServ"), "{screen}");
        assert!(screen.contains("Esc  close"), "{screen}");
        app.state.accounts[0].iserv = true;
        let screen = render_to_text(&mut app, 80, 24);
        assert!(screen.contains("IServ "), "{screen}");
    }

    #[test]
    fn verification_dialog_shows_emoji_and_blocks_clicks_underneath() {
        let mut app = sample();
        open_lunch(&mut app);
        app.state.accounts[0].verified = Some(false);
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("unverified device"), "{screen}");
        // IServ has no encryption: nothing to verify.
        app.state.accounts[0].iserv = true;
        let screen = render_to_text(&mut app, 110, 34);
        assert!(!screen.contains("unverified device"), "{screen}");
        app.state.accounts[0].iserv = false;

        app.tell(Update::Verify(Some(VerifyState::Emojis(vec![
            ("🐶".into(), "Dog".into()),
            ("🔑".into(), "Key".into()),
        ]))));
        let screen = render_to_text(&mut app, 110, 34);
        assert!(screen.contains("Verify"), "{screen}");
        assert!(screen.contains("Dog") && screen.contains("Key"), "{screen}");

        // A click on the sidebar behind the dialog does nothing.
        assert!(click(&mut app, "Dev Chat", &screen).is_empty());
        assert_eq!(
            app.state.open_room.as_ref().map(RoomKey::as_str),
            Some("!lunch")
        );

        let commands = click(&mut app, "Enter They match", &screen);
        assert!(
            matches!(&commands[..], [Command::Verify(VerifyInput::Confirm)]),
            "{commands:?}"
        );
    }

    #[test]
    fn a_kitty_picture_wider_than_the_conversation_is_shown_whole_and_smaller() {
        let mut app = sample();
        app.pictures.graphics = crate::app::Graphics::Kitty;
        app.state.open_room = Some("!lunch".into());
        let mut picture = message("pic", "Amy", "[image] cat.png", 1_000);
        picture.kind = ItemKind::Media;
        picture.image = true;
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![picture],
        });
        app.tell(Update::Preview {
            event_id: "$pic".into(),
            preview: Preview {
                width: 2,
                height: 2,
                pixels: vec![[1, 2, 3, 255]; 4],
                png: b"png".to_vec(),
                png_columns: 60,
                png_rows: 18,
            },
        });
        assert_eq!(app.take_graphics().len(), 1);
        let picture_rows = |screen: &str| -> Vec<usize> {
            let rows = screen.lines();
            rows.map(|line| line.matches('\u{10EEEE}').count())
                .filter(|cells| *cells > 0)
                .collect()
        };

        // Room for all of it: as it was sent.
        let screen = render_to_text(&mut app, 120, 40);
        assert_eq!(picture_rows(&screen), vec![60; 18], "{screen}");
        assert_eq!(app.pictures.take_kitty(), None);

        // A narrow terminal: fewer columns, and fewer rows by as much,
        // of a copy the terminal fits the whole picture into.
        let screen = render_to_text(&mut app, 60, 40);
        let rows = picture_rows(&screen);
        let columns = rows[0];
        assert!(
            columns < 60 && rows.iter().all(|row| *row == columns),
            "{screen}"
        );
        assert_eq!(rows.len(), columns * 18 / 60, "{screen}");
        let copy = app.pictures.take_kitty().expect("a copy for that box");
        assert!(
            copy.starts_with("\x1b_Ga=T,U=1,")
                && copy.contains(&format!(",c={columns},r={},", rows.len())),
            "{copy:?}"
        );
        // Drawn again, nothing is sent again.
        render_to_text(&mut app, 60, 40);
        assert_eq!(app.pictures.take_kitty(), None);
    }

    #[test]
    fn kitty_pictures_reserve_placeholder_cells_and_upload_once() {
        let mut app = sample();
        app.pictures.graphics = crate::app::Graphics::Kitty;
        app.state.open_room = Some("!lunch".into());
        let mut picture = message("pic", "Amy", "[image] cat.png", 1_000);
        picture.kind = ItemKind::Media;
        picture.image = true;
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![picture],
        });
        app.tell(Update::Preview {
            event_id: "$pic".into(),
            preview: Preview {
                width: 2,
                height: 2,
                pixels: vec![[1, 2, 3, 255]; 4],
                png: b"png".to_vec(),
                png_columns: 6,
                png_rows: 2,
            },
        });

        // The picture is uploaded exactly once, as picture 1 in a 6 x 2 box.
        let uploads = app.take_graphics();
        assert_eq!(uploads.len(), 1);
        assert!(uploads[0].contains("i=1,c=6,r=2"), "{:?}", uploads[0]);
        assert!(app.take_graphics().is_empty());

        let screen = render_to_text(&mut app, 100, 24);
        let rows: Vec<&str> = screen
            .lines()
            .filter(|line| line.contains('\u{10EEEE}'))
            .collect();
        assert_eq!(rows.len(), 2, "{screen}");
        assert_eq!(rows[0].matches('\u{10EEEE}').count(), 6);
        assert!(
            !screen.contains('▀'),
            "no half-block fallback when the terminal draws it"
        );

        // A drag over all of it marks the text, not the picture: its
        // cells keep the colour that says which picture they show.
        let area = app.timeline_text.area;
        app.drag = Some(crate::app::Drag {
            from: Position::new(area.x, area.y),
            to: Position::new(area.right() - 1, area.bottom() - 1),
        });
        let backend = ratatui::backend::TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let cells = terminal.backend().buffer().content();
        let pieces: Vec<_> = cells
            .iter()
            .filter(|cell| cell.symbol().starts_with('\u{10EEEE}'))
            .collect();
        assert_eq!(pieces.len(), 12);
        assert!(pieces.iter().all(|cell| cell.fg != app.theme.selection_fg));
        assert!(
            cells
                .iter()
                .any(|cell| cell.symbol() == "A" && cell.bg == app.theme.selection_bg)
        );
        app.drag = None;

        // Leaving the room removes the picture from the terminal.
        let mut commands = Vec::new();
        app.on_hit(HitAction::OpenRoom("!dev".into()), &mut commands);
        let removals = app.take_graphics();
        assert!(
            removals
                .iter()
                .any(|sequence| sequence.contains("a=d,d=I,i=1")),
            "{removals:?}"
        );
    }

    #[test]
    fn narrow_terminals_drop_the_sidebar_but_keep_the_chat() {
        let mut app = sample();
        open_lunch(&mut app);
        let screen = render_to_text(&mut app, 50, 20);
        assert!(!screen.contains("ROOMS"), "{screen}");
        assert!(screen.contains("Pizza it is"), "{screen}");
    }

    #[test]
    fn the_cursor_and_clicks_count_an_emoji_with_a_skin_tone_as_two_cells() {
        // "👍🏽" is two chars, drawn in two cells.
        let (rows, row, col) = composer_layout("👍🏽x", 3, 20);
        assert_eq!(rows, ["👍🏽x"]);
        assert_eq!((row, col), (0, 3));
        assert_eq!(composer_index_at("👍🏽x", 20, 0, 2), 2);
        // A click on its second cell is before it, never inside.
        assert_eq!(composer_index_at("👍🏽x", 20, 0, 1), 0);
    }

    #[test]
    fn a_tab_in_the_message_box_is_a_cell_where_it_is_drawn_and_clicked() {
        let mut app = sample();
        open_lunch(&mut app);
        app.focus = Focus::Composer;
        app.composer.set("a\tb");
        let backend = ratatui::backend::TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let area = app.composer_text_area;
        let buffer = terminal.backend().buffer();
        let drawn: String = (0..4)
            .map(|x| buffer[(area.x + x, area.y)].symbol().to_owned())
            .collect();
        assert_eq!(drawn, "a b ");
        // The cursor after the text, right behind the "b".
        let cursor = terminal.get_cursor_position().unwrap();
        assert_eq!((cursor.x, cursor.y), (area.x + 3, area.y));
        // A click on the "b" lands before it.
        assert_eq!(composer_index_at("a\tb", area.width, 0, 2), 2);
        // What is sent keeps the tab.
        assert_eq!(app.composer.text(), "a\tb");
    }

    #[test]
    fn copy_part_keeps_an_accent_and_a_skin_tone_with_their_character() {
        let mut app = sample();
        open_lunch(&mut app);
        // "café" with the accent as a char of its own, then a thumb with a
        // skin tone; the cursor on the "é", "👍🏽" marked.
        let mut select = TextSelect::new("cafe\u{301} 👍🏽!");
        select.text.set_cursor(6);
        select.anchor = Some(8);
        select.text.set_cursor(3);
        app.overlays.open(select);
        let backend = ratatui::backend::TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let cell_of = |symbol: &str| {
            buffer
                .content()
                .iter()
                .find(|cell| cell.symbol() == symbol)
                .unwrap_or_else(|| panic!("no cell shows {symbol:?}"))
        };
        assert!(cell_of("e\u{301}").modifier.contains(Modifier::REVERSED));
        assert_eq!(cell_of("👍🏽").bg, app.theme.selection_bg);
    }

    #[test]
    fn composer_wraps_and_tracks_the_cursor() {
        let (rows, row, col) = composer_layout("abcdefgh", 8, 5);
        assert_eq!(rows, ["abcde", "fgh"]);
        assert_eq!((row, col), (1, 3));
        let (rows, row, col) = composer_layout("abcde", 5, 5);
        assert_eq!(rows.len(), 2);
        assert_eq!((row, col), (1, 0));
        let (_, row, col) = composer_layout("abcdefgh", 2, 5);
        assert_eq!((row, col), (0, 2));
    }

    #[test]
    fn marks_asked_in_turn_say_what_looking_at_each_of_them_says() {
        // Overlapping, touching, empty, out of order, as LanguageTool's
        // findings can be.
        let marks = [
            (12, 15),
            (2, 5),
            (4, 9),
            (9, 10),
            (20, 20),
            (30, 31),
            (2, 3),
        ];
        let mut asked = Marks::new(&marks);
        for index in 0..40 {
            let naive = marks
                .iter()
                .any(|(start, end)| (*start..*end).contains(&index));
            assert_eq!(asked.at(index), naive, "{index}");
        }
        assert!(!Marks::new(&[]).at(0));
    }

    #[test]
    fn a_tab_in_a_message_or_a_name_shows_as_space() {
        let mut app = sample();
        app.state.rooms[0].name = "Lunch\tClub".into();
        open_lunch(&mut app);
        app.tell(Update::Timeline {
            room: "!lunch".into(),
            items: vec![message(
                "1",
                "Amy",
                "Name\tAge\n- Amy\t31",
                1_700_000_000_000,
            )],
        });
        let screen = render_to_text(&mut app, 100, 24);
        assert!(screen.contains("Name    Age"), "{screen}");
        assert!(screen.contains("• Amy    31"), "{screen}");
        assert!(screen.contains("Lunch Club"), "{screen}");
        assert_eq!(fit("a\tb", 10), "a b");
    }

    #[test]
    fn fit_truncates_by_terminal_width() {
        assert_eq!(fit("Lunch Club", 20), "Lunch Club");
        assert_eq!(fit("Lunch Club", 6), "Lunch…");
    }
}
