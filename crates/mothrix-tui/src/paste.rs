// SPDX-License-Identifier: MPL-2.0

//! Pasted text that came as key presses, taken for what it is.
//!
//! On Windows the console has no bracketed paste: what the terminal
//! pastes (Windows Terminal's Ctrl+V, a right click) comes as one key
//! press per character, and each line break as Enter, which sends. So
//! there the main loop reads what comes right after a key press
//! ([`QUIET`]) as one burst, and [`burst`] makes a burst of text with a
//! line break in it one pasted text, wherever the line break is: nobody
//! types a key and Enter that close together, so a pasted text never
//! sends, also one that ends in a line break or was cut after one. An
//! Enter alone is a key and sends; so is a burst with keys a paste does
//! not have (arrows, Backspace). Keys typed ahead while the screen was
//! busy that end in Enter go into the box too, and a second Enter sends
//! them. The mouse, focus and the window's size inside a burst are no
//! part of the text: they follow it.

use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind};

/// How long after one key the next counts as part of the same burst.
pub const QUIET: Duration = Duration::from_millis(10);

/// Whether the loop should look for more keys after this event.
pub fn starts_burst(event: &Event) -> bool {
    matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release)
}

/// The events of a burst, or one pasted text in their place, followed
/// by what of the burst were no keys.
pub fn burst(events: Vec<Event>) -> Vec<Event> {
    let Some(text) = text_of(&events) else {
        return events;
    };
    std::iter::once(Event::Paste(text))
        .chain(
            events
                .into_iter()
                .filter(|event| !matches!(event, Event::Key(_))),
        )
        .collect()
}

/// The text the burst's keys type, if it is text with a line break and
/// more than that one key.
fn text_of(events: &[Event]) -> Option<String> {
    let mut text = String::new();
    let mut broken = false;
    let mut presses = 0;
    // The last key was a carriage return: a line feed after it is the
    // same line break ("\r\n").
    let mut after_return = false;
    for event in events {
        let Event::Key(KeyEvent { code, kind, .. }) = event else {
            continue;
        };
        if *kind == KeyEventKind::Release {
            continue;
        }
        presses += 1;
        let line_feed = *code == KeyCode::Char('\n');
        if line_feed && after_return {
            after_return = false;
            continue;
        }
        after_return = matches!(code, KeyCode::Enter | KeyCode::Char('\r'));
        // Modifiers say nothing here: a pasted "@" can come as AltGr+Q.
        let typed = match code {
            KeyCode::Enter | KeyCode::Char('\n' | '\r') => {
                broken = true;
                '\n'
            }
            KeyCode::Tab => '\t',
            KeyCode::Char(c) => *c,
            _ => return None,
        };
        text.push(typed);
    }
    (broken && presses > 1).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn press(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn release(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new_with_kind(
            code,
            KeyModifiers::NONE,
            KeyEventKind::Release,
        ))
    }

    fn typed(text: &str) -> Vec<Event> {
        text.chars()
            .flat_map(|c| {
                let code = match c {
                    '\r' => KeyCode::Enter,
                    '\t' => KeyCode::Tab,
                    c => KeyCode::Char(c),
                };
                [press(code), release(code)]
            })
            .collect()
    }

    #[test]
    fn lines_that_came_as_keys_are_one_pasted_text() {
        assert_eq!(
            burst(typed("first line\rsecond\tline\r")),
            [Event::Paste("first line\nsecond\tline\n".into())]
        );
        // Line breaks as the clipboard had them, and AltGr's "@".
        let mut events = typed("a\r");
        events.push(press(KeyCode::Char('\n')));
        events.push(press(KeyCode::Char('\n')));
        events.push(Event::Key(KeyEvent::new(
            KeyCode::Char('@'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        )));
        assert_eq!(burst(events), [Event::Paste("a\n\n@".into())]);
    }

    #[test]
    fn a_pasted_text_never_sends() {
        // Ending in a line break, and cut right after one: the rest
        // comes as a burst of its own.
        let mut events = typed("abc\r");
        events.push(press(KeyCode::Char('\n')));
        assert_eq!(burst(events), [Event::Paste("abc\n".into())]);
        assert_eq!(burst(typed("first\r")), [Event::Paste("first\n".into())]);
        assert_eq!(burst(typed("\rsecond")), [Event::Paste("\nsecond".into())]);
        // Empty lines alone.
        assert_eq!(burst(typed("\r\r")), [Event::Paste("\n\n".into())]);
    }

    #[test]
    fn enter_alone_and_text_without_a_line_break_stay_keys() {
        let events = vec![press(KeyCode::Enter)];
        assert_eq!(burst(events.clone()), events);
        let events = typed("\r");
        assert_eq!(burst(events.clone()), events);
        let events = typed("abc");
        assert_eq!(burst(events.clone()), events);
    }

    #[test]
    fn a_burst_with_other_keys_is_left_as_it_is() {
        let mut events = typed("a\rb");
        events.insert(2, press(KeyCode::Up));
        assert_eq!(burst(events.clone()), events);
    }

    #[test]
    fn the_mouse_and_focus_inside_a_paste_follow_its_text() {
        let mut events = typed("a\rb");
        events.insert(2, Event::FocusLost);
        events.push(Event::Resize(80, 24));
        assert_eq!(
            burst(events),
            [
                Event::Paste("a\nb".into()),
                Event::FocusLost,
                Event::Resize(80, 24)
            ]
        );
    }
}
