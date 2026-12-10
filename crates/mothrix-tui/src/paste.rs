// SPDX-License-Identifier: MPL-2.0

//! Pasted text that came as key presses, taken for what it is.
//!
//! On Windows the console has no bracketed paste: what the terminal
//! pastes (Windows Terminal's Ctrl+V, a right click) comes as one key
//! press per character, and each line break as Enter, which sends. So
//! there the main loop reads what comes right after a key press
//! ([`QUIET`]) as one burst, and [`burst`] makes a burst that has more
//! text after an Enter one pasted text. Nobody types a key that soon
//! after Enter; a burst with Enter only at its end (keys typed while the
//! screen was busy) stays keys, so that Enter still sends.

use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind};

/// How long after one key the next counts as part of the same burst.
pub const QUIET: Duration = Duration::from_millis(10);

/// Whether the loop should look for more keys after this event.
pub fn starts_burst(event: &Event) -> bool {
    matches!(event, Event::Key(key) if key.kind != KeyEventKind::Release)
}

/// The events of a burst, or one pasted text in their place.
pub fn burst(events: Vec<Event>) -> Vec<Event> {
    match text_of(&events) {
        Some(text) => vec![Event::Paste(text)],
        None => events,
    }
}

/// The text the burst types, if it is text with a line break inside.
fn text_of(events: &[Event]) -> Option<String> {
    let mut text = String::new();
    let mut broken = false;
    let mut more_after_break = false;
    // The last key was a carriage return: a line feed after it is the
    // same line break ("\r\n").
    let mut after_return = false;
    for event in events {
        let Event::Key(KeyEvent { code, kind, .. }) = event else {
            return None;
        };
        if *kind == KeyEventKind::Release {
            continue;
        }
        let line_feed = *code == KeyCode::Char('\n');
        if line_feed && after_return {
            after_return = false;
            continue;
        }
        after_return = matches!(code, KeyCode::Enter | KeyCode::Char('\r'));
        // Modifiers say nothing here: a pasted "@" can come as AltGr+Q.
        let typed = match code {
            KeyCode::Enter | KeyCode::Char('\n' | '\r') => {
                text.push('\n');
                broken = true;
                continue;
            }
            KeyCode::Tab => '\t',
            KeyCode::Char(c) => *c,
            _ => return None,
        };
        more_after_break |= broken;
        text.push(typed);
    }
    more_after_break.then_some(text)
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
    fn keys_typed_ahead_stay_keys_and_enter_at_the_end_sends() {
        let events = typed("hi\r");
        assert_eq!(burst(events.clone()), events);
        // One key alone, and no line break at all.
        let events = vec![press(KeyCode::Enter)];
        assert_eq!(burst(events.clone()), events);
        let events = typed("abc");
        assert_eq!(burst(events.clone()), events);
    }

    #[test]
    fn a_burst_with_other_keys_or_the_mouse_is_left_as_it_is() {
        let mut events = typed("a\rb");
        events.insert(2, press(KeyCode::Up));
        assert_eq!(burst(events.clone()), events);
        let mut events = typed("a\rb");
        events.push(Event::FocusLost);
        assert_eq!(burst(events.clone()), events);
    }
}
