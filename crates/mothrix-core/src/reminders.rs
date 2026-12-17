// SPDX-License-Identifier: MPL-2.0

//! Reminders: a message to come back to at a time, for the user alone
//! (a pin is for everyone in the room). A reminder names its message,
//! the room's key (which names the account's profile), the thread it was
//! shown in, the event's id, and says when it is due and when it was
//! made. It holds who wrote the message and its words in one line, as
//! they were when it was made ([`Said`]; none where the message was not
//! among what was loaded): the iPhone's notification says them while
//! the app is closed and nothing can be looked up. The room's name is
//! looked up when it is shown.
//!
//! They are this device's only: no server hears of them, no account data
//! holds them. Each front end keeps its own file, as with the drafts
//! (the terminal in its `state.json`, the app's screens in
//! `screens-reminders.json`: both may run at once), each as
//! [`Reminders`] serializes them.
//!
//! The rules are here for every front end: the times offered
//! ([`choices`]), a time typed and how it is read ([`typed`]), one
//! reminder per message, which are due and that each
//! is told once per run ([`ClientState::reminders_told`]), what a list
//! shows ([`ClientState::reminder_rows`]) and why one cannot be opened
//! ([`ClientState::reminder_gone`]). The time and its zone are handed in
//! (a front end's [`Clock`]), so that the rules are tested with fixed
//! ones. Nothing here touches the SDK's store, so a front end's timer
//! for the next one due may run while the iPhone app is paused.

use std::collections::HashSet;

use chrono::{
    DateTime, Datelike, Duration, LocalResult, NaiveDate, NaiveDateTime, NaiveTime, TimeZone,
    Timelike, Weekday,
};
use serde::{Deserialize, Serialize};

use crate::{
    client_state::{ClientState, NOTIFICATION_WARMUP},
    model::Conversation,
    room_key::RoomKey,
};

/// The hour of the morning a reminder for another day is due at.
const MORNING: u32 = 9;

/// The hours "later today" lies ahead, before it is put on the full hour.
const LATER: i64 = 3;

/// Where a front end takes the time and its zone from, for what is
/// here: this computer's, or one moment a test names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Clock {
    #[default]
    Wall,
    At(DateTime<chrono::FixedOffset>),
}

impl Clock {
    /// Now, in seconds since 1970.
    pub fn secs(self) -> i64 {
        match self {
            Clock::Wall => chrono::Local::now().timestamp(),
            Clock::At(now) => now.timestamp(),
        }
    }

    /// The times a reminder is offered for now ([`choices`]).
    pub fn choices(self) -> Vec<Choice> {
        match self {
            Clock::Wall => choices(&chrono::Local::now()),
            Clock::At(now) => choices(&now),
        }
    }

    /// The time `text` names now, or why it names none ([`typed`]).
    pub fn typed(self, text: &str) -> Result<Typed, String> {
        match self {
            Clock::Wall => typed(text, &chrono::Local::now()),
            Clock::At(now) => typed(text, &now),
        }
    }

    /// Today's date in the clock's zone, as an ISO date ("2026-12-15"):
    /// a screen's calendar offers no day before it.
    pub fn today(self) -> String {
        let today = match self {
            Clock::Wall => chrono::Local::now().date_naive(),
            Clock::At(now) => now.date_naive(),
        };
        today.format("%Y-%m-%d").to_string()
    }

    /// The reminders of `state` as a list shows them now
    /// ([`ClientState::reminder_rows`]).
    pub fn rows(self, state: &ClientState) -> Vec<ReminderRow> {
        match self {
            Clock::Wall => state.reminder_rows(&chrono::Local::now()),
            Clock::At(now) => state.reminder_rows(&now),
        }
    }
}

/// One reminder: the message, and when.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    /// The room of the message (its key).
    pub room: RoomKey,
    /// The thread the message was shown in (its first message's id);
    /// none for the room's own conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// The message.
    pub event_id: String,
    /// When it is due, in seconds since 1970 (UTC).
    pub due: i64,
    /// When it was made, the same way; rescheduling leaves it.
    pub made: i64,
    /// Who wrote the message and what, as it was when the reminder was
    /// made; none where the message was not loaded then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Said>,
}

/// What a reminder keeps of its message: its sender's name and its
/// words in one line ([`crate::message::one_line`]), in the front
/// end's private file beside the drafts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub sender: String,
    pub text: String,
}

/// The reminders, and which of them the user was told are due in this
/// run (never kept: at the next start the due ones are told again).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "serde_json::Value", into = "Kept")]
pub struct Reminders {
    list: Vec<Reminder>,
    told: HashSet<(RoomKey, String)>,
}

impl PartialEq for Reminders {
    /// Alike where they hold the same reminders: what was told is this
    /// run's.
    fn eq(&self, other: &Self) -> bool {
        self.list == other.list
    }
}

/// The reminders as a file keeps them.
#[derive(Serialize)]
struct Kept {
    /// The shape of the file, for a build that reads another one.
    version: u32,
    reminders: Vec<Reminder>,
}

impl From<Reminders> for Kept {
    fn from(reminders: Reminders) -> Self {
        Self {
            version: 1,
            reminders: reminders.list,
        }
    }
}

impl From<serde_json::Value> for Reminders {
    /// As read from a file: every entry that is a reminder, and nothing
    /// of what is not (a damaged file, a later build's other shape), so
    /// that the file around it (the terminal's `state.json`) still reads.
    /// One message has one reminder: of two, the one listed later.
    fn from(kept: serde_json::Value) -> Self {
        let mut reminders = Self::default();
        let entries = kept
            .get("reminders")
            .and_then(serde_json::Value::as_array)
            .map_or(&[][..], Vec::as_slice);
        for entry in entries {
            if let Ok(reminder) = serde_json::from_value::<Reminder>(entry.clone())
                && !reminder.room.is_empty()
                && !reminder.event_id.is_empty()
            {
                reminders.put(reminder);
            }
        }
        reminders
    }
}

impl Reminders {
    /// What `text` (a file's) holds of reminders; none where it is no
    /// JSON at all.
    pub fn read(text: &[u8]) -> Self {
        serde_json::from_slice::<serde_json::Value>(text)
            .map(Self::from)
            .unwrap_or_default()
    }

    /// Where the reminder of this message is in the list.
    fn position(&self, room: &RoomKey, event_id: &str) -> Option<usize> {
        self.list
            .iter()
            .position(|kept| kept.room == *room && kept.event_id == event_id)
    }

    /// Keep `reminder` in place of the one its message has, if it has one.
    fn put(&mut self, reminder: Reminder) {
        match self.position(&reminder.room, &reminder.event_id) {
            Some(at) => self.list[at] = reminder,
            None => self.list.push(reminder),
        }
    }

    /// The reminder of the message `event_id` of `room`.
    pub fn get(&self, room: &RoomKey, event_id: &str) -> Option<&Reminder> {
        self.position(room, event_id).map(|at| &self.list[at])
    }

    /// Remind of the message `event_id` of `room`, shown in `thread`, at
    /// `due`. A message has one reminder: one it has already is put to
    /// that time (and keeps when it was made and where it was shown).
    /// It is told when it is due then, also where it was told before.
    pub fn set(
        &mut self,
        room: &RoomKey,
        thread: Option<&str>,
        event_id: &str,
        due: i64,
        made: i64,
    ) {
        if !self.reschedule(room, event_id, due) {
            self.list.push(Reminder {
                room: room.clone(),
                thread: thread.map(str::to_owned),
                event_id: event_id.to_owned(),
                due,
                made,
                said: None,
            });
        }
    }

    /// Keep what the message of a reminder says. Whether there is one.
    pub fn say(&mut self, room: &RoomKey, event_id: &str, said: Said) -> bool {
        let Some(at) = self.position(room, event_id) else {
            return false;
        };
        self.list[at].said = Some(said);
        true
    }

    /// Put the reminder of this message to another time; it is told
    /// again when that has come. Whether there is one.
    pub fn reschedule(&mut self, room: &RoomKey, event_id: &str, due: i64) -> bool {
        let Some(at) = self.position(room, event_id) else {
            return false;
        };
        self.list[at].due = due;
        self.told.remove(&(room.clone(), event_id.to_owned()));
        true
    }

    /// No reminder of this message any more. Whether there was one.
    pub fn dismiss(&mut self, room: &RoomKey, event_id: &str) -> bool {
        let Some(at) = self.position(room, event_id) else {
            return false;
        };
        self.list.remove(at);
        self.told.remove(&(room.clone(), event_id.to_owned()));
        true
    }

    /// The reminders due at `now` (seconds since 1970), the one due
    /// longest first.
    pub fn due(&self, now: i64) -> Vec<&Reminder> {
        let mut due: Vec<&Reminder> = self.list.iter().filter(|kept| kept.due <= now).collect();
        due.sort_by_key(|kept| kept.due);
        due
    }

    /// The reminders due at `now` that were not told yet, which they are
    /// from now on: each is told once per run, and once more after it
    /// was put to another time.
    pub fn take_due(&mut self, now: i64) -> Vec<Reminder> {
        let news: Vec<Reminder> = self
            .due(now)
            .into_iter()
            .filter(|kept| {
                !self
                    .told
                    .contains(&(kept.room.clone(), kept.event_id.clone()))
            })
            .cloned()
            .collect();
        for told in &news {
            self.told.insert((told.room.clone(), told.event_id.clone()));
        }
        news
    }

    /// When the next reminder that is not due at `now` will be: what a
    /// front end's timer waits for.
    pub fn next_due(&self, now: i64) -> Option<i64> {
        self.list
            .iter()
            .map(|kept| kept.due)
            .filter(|due| *due > now)
            .min()
    }

    /// No reminder of `room` any more (the room was left). Whether there
    /// was one.
    pub fn forget_room(&mut self, room: &RoomKey) -> bool {
        let before = self.list.len();
        self.list.retain(|kept| kept.room != *room);
        self.told.retain(|(of, _)| of != room);
        self.list.len() != before
    }

    /// No reminder of the account of `profile` any more: it was signed
    /// out, or another account takes its name. A room key is the
    /// profile's by its prefix, as with the drafts. Whether there was one.
    pub fn forget_profile(&mut self, profile: &str) -> bool {
        let prefixes = [crate::accounts::prefix_for(profile)];
        let before = self.list.len();
        self.list
            .retain(|kept| crate::accounts::split(&prefixes, &kept.room).is_none());
        self.told
            .retain(|(room, _)| crate::accounts::split(&prefixes, room).is_none());
        self.list.len() != before
    }

    /// Only the reminders of the rooms `keep` says yes to.
    pub fn retain_rooms(&mut self, mut keep: impl FnMut(&RoomKey) -> bool) {
        self.list.retain(|kept| keep(&kept.room));
    }

    /// These reminders too, in place of any of the same messages.
    pub fn extend(&mut self, other: Reminders) {
        for reminder in other.list {
            self.put(reminder);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Reminder> {
        self.list.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }
}

/// A time a reminder is offered for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Sixty minutes from now, to the minute.
    InAnHour,
    /// Three hours from now, on the full hour before that (at 14:20 it
    /// is 17:00, so two to three hours ahead). Offered only while that
    /// is still today: until 20:59, for 23:00.
    LaterToday,
    /// The next calendar day at 9:00, whatever the time is now (at half
    /// past midnight it is the morning after the one that comes).
    TomorrowMorning,
    /// The next Monday at 9:00; on a Monday the one seven days on.
    NextWeek,
}

impl When {
    /// All of them, in the order they are offered.
    pub const ALL: [When; 4] = [
        When::InAnHour,
        When::LaterToday,
        When::TomorrowMorning,
        When::NextWeek,
    ];

    /// The name a front end sends it by.
    pub fn key(self) -> &'static str {
        match self {
            When::InAnHour => "hour",
            When::LaterToday => "today",
            When::TomorrowMorning => "tomorrow",
            When::NextWeek => "week",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|when| when.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            When::InAnHour => "In an hour",
            When::LaterToday => "Later today",
            When::TomorrowMorning => "Tomorrow morning",
            When::NextWeek => "Next week",
        }
    }

    /// The time it means at `now`, in `now`'s time zone; none where it
    /// is not offered then (later today, late in the evening), or where
    /// the zone has no such time (a morning hour that a change of the
    /// clocks leaves out).
    pub fn at<Tz: TimeZone>(self, now: &DateTime<Tz>) -> Option<DateTime<Tz>> {
        let on = |days: i64, hour: u32| {
            let day = now.date_naive() + Duration::days(days);
            let time = NaiveTime::from_hms_opt(hour, 0, 0)?;
            now.timezone()
                .from_local_datetime(&day.and_time(time))
                .earliest()
        };
        match self {
            // To the minute, by taking the seconds off: setting them on
            // the local time finds none where the clocks show that hour
            // twice.
            When::InAnHour => {
                let at = now.clone() + Duration::hours(1);
                Some(
                    at.clone()
                        - Duration::seconds(i64::from(at.second()))
                        - Duration::nanoseconds(i64::from(at.nanosecond())),
                )
            }
            When::LaterToday => {
                let hour = now.hour() + LATER as u32;
                (hour < 24).then(|| on(0, hour)).flatten()
            }
            When::TomorrowMorning => on(1, MORNING),
            When::NextWeek => {
                let since_monday = i64::from(now.weekday().num_days_from_monday());
                on(7 - since_monday, MORNING)
            }
        }
    }
}

/// One of the times offered now, as a front end lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Choice {
    /// What a front end sends to take it ([`When::key`]).
    pub key: String,
    /// "Tomorrow morning".
    pub label: String,
    /// The time it means, in words: "tomorrow 9:00".
    pub when: String,
    /// That time, in seconds since 1970.
    pub due: i64,
}

/// The times a reminder is offered for at `now`, soonest first: the
/// message menu's "Remind me" and a reminder's rescheduling list these.
pub fn choices<Tz: TimeZone>(now: &DateTime<Tz>) -> Vec<Choice> {
    When::ALL
        .into_iter()
        .filter_map(|when| {
            let at = when.at(now)?;
            Some(Choice {
                key: when.key().to_owned(),
                label: when.label().to_owned(),
                when: day_and_time(&at, now),
                due: at.timestamp(),
            })
        })
        .collect()
}

/// A time the user typed, as it was read ([`typed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    /// The time, in seconds since 1970.
    pub due: i64,
    /// The time in words, as a choice says its own ("tomorrow 9:00",
    /// "Thu 24 Dec, 15:30"): shown before it is taken, so that a date
    /// read another way than it was meant is seen.
    pub when: String,
}

/// What a field for a typed time says while it is empty.
pub const TYPED_HINT: &str = "A time (15:30), a day (fri, 24.12.) or both.";

/// What is said of text that is no time and no day.
const NOT_READ: &str = "Not read as a time. Type one like 15:30, tomorrow 9:00 or 24.12. 15:30.";

/// How many years ahead a day without a year is looked for: far enough
/// for a 29 February after a year that is divisible by four and has none
/// (2100).
const YEARS_AHEAD: i32 = 8;

/// A day as it was typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    /// So many days from today ("today", "tomorrow").
    Ahead(i64),
    /// The next such weekday, never today.
    Next(Weekday),
    /// A day and a month, of the year where one was typed.
    Date {
        day: u32,
        month: u32,
        year: Option<i32>,
    },
}

/// A word as the time of day it is ("15:30", "9:05": hour and minute),
/// why it is none though it looks like one ("25:00"), or nothing where
/// it is something else.
fn time_typed(word: &str) -> Option<Result<NaiveTime, String>> {
    let (hour, minute) = word.split_once(':')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(hour) || hour.len() > 2 || !digits(minute) || minute.len() != 2 {
        return None;
    }
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    Some(
        NaiveTime::from_hms_opt(hour, minute, 0).ok_or_else(|| {
            format!("No such time: {hour}:{minute:02}. Type one like 9:05 or 15:30.")
        }),
    )
}

/// A word as the day it names, or nothing where it names none: "today",
/// "tomorrow", a weekday in English, short or long, "2026-12-24",
/// "24.12.2026" (also "24.12.26"), "24.12." and "24.12".
fn day_typed(word: &str) -> Option<Day> {
    let named = match word {
        "today" => Some(Day::Ahead(0)),
        "tomorrow" => Some(Day::Ahead(1)),
        "mon" | "monday" => Some(Day::Next(Weekday::Mon)),
        "tue" | "tues" | "tuesday" => Some(Day::Next(Weekday::Tue)),
        "wed" | "wednesday" => Some(Day::Next(Weekday::Wed)),
        "thu" | "thur" | "thurs" | "thursday" => Some(Day::Next(Weekday::Thu)),
        "fri" | "friday" => Some(Day::Next(Weekday::Fri)),
        "sat" | "saturday" => Some(Day::Next(Weekday::Sat)),
        "sun" | "sunday" => Some(Day::Next(Weekday::Sun)),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    // A number of at most `longest` digits, and nothing else.
    let number = |part: &str, longest: usize| -> Option<u32> {
        let digits = !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        (digits && part.len() <= longest)
            .then(|| part.parse().ok())
            .flatten()
    };
    let parts: Vec<&str> = word.split('-').collect();
    if let [year, month, day] = parts[..] {
        return Some(Day::Date {
            day: number(day, 2)?,
            month: number(month, 2)?,
            year: Some((year.len() == 4).then(|| number(year, 4)).flatten()? as i32),
        });
    }
    let parts: Vec<&str> = word.split('.').collect();
    let (day, month, year) = match parts[..] {
        [day, month] | [day, month, ""] => (day, month, None),
        // Two digits are a year of this century.
        [day, month, year] => match year.len() {
            2 => (day, month, Some(2000 + number(year, 2)? as i32)),
            4 => (day, month, Some(number(year, 4)? as i32)),
            _ => return None,
        },
        _ => return None,
    };
    Some(Day::Date {
        day: number(day, 2)?,
        month: number(month, 2)?,
        year,
    })
}

/// The time `text` names at `now`, in `now`'s time zone, or why it names
/// none, as a sentence that says what to type. Every front end reads a
/// typed time with this, at each key and when it is taken.
///
/// It reads a time of day ("15:30", "9:05": today where that is still
/// to come, else tomorrow), a day (at nine in the morning: "today",
/// "tomorrow", a weekday in English, short or long, which is the next
/// such day and never today, "2026-12-24", "24.12.2026", and "24.12."
/// or "24.12", the next such day whose time is still to come), or a day
/// and a time in either order ("fri 15:30", "15:30 24.12.", also
/// "2026-12-24T15:30" and "tomorrow at 9:00"). Capitals and spaces
/// count for nothing.
///
/// Refused are a time that has passed, a day or a time of day there is
/// none of (30.2., 25:00), a time the zone's clocks leave out on that
/// day, and what is none of the above. No time is too far ahead: a year
/// has to have four digits (or two, of this century), and what it then
/// says ([`Typed::when`], with the year) is shown before it is taken.
pub fn typed<Tz: TimeZone>(text: &str, now: &DateTime<Tz>) -> Result<Typed, String> {
    let at = read(text, now)?;
    Ok(Typed {
        due: at.timestamp(),
        when: day_and_time(&at, now),
    })
}

/// [`typed`], as the time itself.
fn read<Tz: TimeZone>(text: &str, now: &DateTime<Tz>) -> Result<DateTime<Tz>, String> {
    let text = text.to_lowercase();
    let mut day = None;
    let mut time = None;
    for word in text.split_whitespace() {
        let word = word.trim_end_matches(',');
        // "2026-12-24t15:30" is a day and a time; no day's name has a
        // "t" after a digit.
        let halves = match word.split_once('t') {
            Some((before, after)) if before.ends_with(|last: char| last.is_ascii_digit()) => {
                vec![before, after]
            }
            _ => vec![word],
        };
        for half in halves {
            if half == "at" || half.is_empty() {
                continue;
            }
            if let Some(read) = time_typed(half) {
                // One time of day, not two.
                if time.replace(read?).is_some() {
                    return Err(NOT_READ.to_owned());
                }
            } else if let Some(read) = day_typed(half) {
                if day.replace(read).is_some() {
                    return Err(NOT_READ.to_owned());
                }
            } else {
                return Err(NOT_READ.to_owned());
            }
        }
    }
    let morning = NaiveTime::from_hms_opt(MORNING, 0, 0).ok_or(NOT_READ)?;
    let today = now.date_naive();
    // The time in the zone, where its clocks have it on that day (the
    // earlier one where they have it twice).
    let zoned = |at: NaiveDateTime| match now.timezone().from_local_datetime(&at) {
        LocalResult::None => Err(format!(
            "The clocks leave {}:{:02} out on that day. Type another time, like 15:30 or tomorrow 9:00.",
            at.hour(),
            at.minute()
        )),
        found => found.earliest().ok_or_else(|| NOT_READ.to_owned()),
    };
    // The first moment at the local time `at` that is still to come;
    // none where it is past. Where the clocks leave it out it is
    // refused, but only if it would be to come: a day it is past is not
    // the one meant.
    let coming = |at: NaiveDateTime| match now.timezone().from_local_datetime(&at) {
        LocalResult::None => (at > now.naive_local()).then(|| zoned(at)),
        found => [found.clone().earliest(), found.latest()]
            .into_iter()
            .flatten()
            .find(|at| at > now)
            .map(Ok),
    };
    // That time, where it is still to come.
    let ahead = |at: DateTime<Tz>| match at > *now {
        true => Ok(at),
        false => Err(format!(
            "That is past: {}. Type a time still to come, like 15:30 or tomorrow 9:00.",
            day_and_time(&at, now)
        )),
    };
    match (day, time) {
        (None, None) => Err(NOT_READ.to_owned()),
        // A time of day alone: today's, or tomorrow's once that passed.
        (None, Some(time)) => coming(today.and_time(time))
            .unwrap_or_else(|| zoned((today + Duration::days(1)).and_time(time))),
        (Some(Day::Ahead(days)), time) => ahead(zoned(
            (today + Duration::days(days)).and_time(time.unwrap_or(morning)),
        )?),
        (Some(Day::Next(weekday)), time) => {
            let from = i64::from(today.weekday().num_days_from_monday());
            let to = i64::from(weekday.num_days_from_monday());
            // One to seven days on: today's weekday is next week's.
            let days = (to - from + 6).rem_euclid(7) + 1;
            zoned((today + Duration::days(days)).and_time(time.unwrap_or(morning)))
        }
        (Some(Day::Date { day, month, year }), time) => {
            // Said from the numbers read, not with the text typed.
            let none = || {
                format!(
                    "No such day: {day}.{month}.{} Type a date like 24.12. or 2026-12-24.",
                    year.map(|year| format!("{year}.")).unwrap_or_default()
                )
            };
            let time = time.unwrap_or(morning);
            if let Some(year) = year {
                let date = NaiveDate::from_ymd_opt(year, month, day).ok_or_else(none)?;
                return ahead(zoned(date.and_time(time))?);
            }
            // Without a year: the next such day whose time is to come.
            for year in today.year()..=today.year() + YEARS_AHEAD {
                let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                    continue;
                };
                if let Some(found) = coming(date.and_time(time)) {
                    return found;
                }
            }
            Err(none())
        }
    }
}

/// "9:05", "14:00".
fn clock<Tz: TimeZone>(at: &DateTime<Tz>) -> String {
    format!("{}:{:02}", at.hour(), at.minute())
}

fn weekday(day: Weekday) -> &'static str {
    match day {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The day and time of `at` as said at `now`: "today 17:00", "tomorrow
/// 9:00", "yesterday 14:00", a weekday for the six days after tomorrow
/// ("Sat 9:00"), else the date ("Mon 21 Dec, 9:00", with the year where
/// it is another).
fn day_and_time<Tz: TimeZone>(at: &DateTime<Tz>, now: &DateTime<Tz>) -> String {
    let days = (at.date_naive() - now.date_naive()).num_days();
    let time = clock(at);
    match days {
        0 => format!("today {time}"),
        1 => format!("tomorrow {time}"),
        -1 => format!("yesterday {time}"),
        2..=6 => format!("{} {time}", weekday(at.weekday())),
        _ => {
            let month = MONTHS[at.month0() as usize];
            let year = if at.year() == now.year() {
                String::new()
            } else {
                format!(" {}", at.year())
            };
            format!(
                "{} {} {month}{year}, {time}",
                weekday(at.weekday()),
                at.day()
            )
        }
    }
}

/// When a reminder is due, in words, as every front end says it: "due
/// since 14:00" (today), "due since yesterday 14:00", "due since Mon 14
/// Dec, 14:00" for one whose time has come, else the day and time
/// ("today 17:00", "tomorrow 9:00", "Sat 9:00", "Mon 21 Dec, 9:00").
pub fn due_line<Tz: TimeZone>(due: i64, now: &DateTime<Tz>) -> String {
    let Some(at) = now.timezone().timestamp_opt(due, 0).single() else {
        return String::new();
    };
    let said = day_and_time(&at, now);
    if due > now.timestamp() {
        return said;
    }
    let said = said.strip_prefix("today ").unwrap_or(&said);
    format!("due since {said}")
}

/// Why a reminder's message cannot be gone to ([`ClientState::reminder_gone`]),
/// as a list says it beside the reminder.
pub const NOT_SIGNED_IN: &str = "its account is not signed in here";
pub const NOT_LISTED: &str = "its chat is not in the room list";

/// One reminder as a list of them shows it (the terminal's `/reminders`,
/// the screens' "Reminders" page): where its message is and when it is
/// due, all looked up now, since the reminder keeps no words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ReminderRow {
    /// The room of the message (its key).
    pub room: RoomKey,
    /// The thread it was shown in, if in one.
    pub thread: Option<String>,
    pub event_id: String,
    /// The label of the room's account where there are several, else
    /// empty.
    pub account: String,
    /// The room's name, as the room list has it now; empty where the
    /// room is not listed.
    pub room_name: String,
    pub is_dm: bool,
    /// Where in the room, in words: "in a thread", or empty.
    pub place: String,
    /// When it is due, in words ([`due_line`]).
    pub when: String,
    /// Its time has come.
    pub due: bool,
    /// Why its message cannot be gone to ([`NOT_SIGNED_IN`],
    /// [`NOT_LISTED`]); empty where it can. Such a one is only dismissed
    /// or put to another time: nothing else opens in its place.
    pub gone: String,
    /// The message's words in one line, where it is among what is loaded
    /// of the conversation shown; else empty. Nothing is loaded for it.
    pub text: String,
}

/// A reminder still to come, as a device is asked to say it by itself
/// when its time comes ([`ClientState::reminder_alarms`]): the iPhone
/// says nothing while the app is closed, so the app hands iOS these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    /// The room of the message (its key), its thread and the message:
    /// what opens when the notification is tapped.
    pub room: RoomKey,
    pub thread: Option<String>,
    pub event_id: String,
    /// When it is due, in seconds since 1970 (UTC).
    pub at: i64,
    /// "Reminder: Lunch", with the room's name.
    pub title: String,
    /// Who wrote the message and what, as the reminder keeps it ("Amy:
    /// See you at noon"); "A message in Lunch." where it keeps none.
    pub body: String,
}

/// How many reminders a device is asked to say by itself, the next
/// ones first (iOS keeps 64 notifications to come per app).
pub const ALARMS: usize = 32;

/// What a front end says once about reminders whose time has come
/// ([`ClientState::reminders_told`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    /// "Reminder: a message in Lunch.", "3 reminders are due."
    pub line: String,
    /// The room a notification about it leads to (its key): the
    /// reminder's, of several the first due whose room is listed; none
    /// where no room of them is listed.
    pub room: Option<RoomKey>,
    /// The desktop is to be told too: the preferences want
    /// notifications, the user is not looking at mothrix, and there is
    /// a room for the notification to lead to.
    pub notify: bool,
}

impl ClientState {
    /// Remind of the message `event_id`, shown in the conversation `of`
    /// (the one it was chosen in), at `due`, made at `now` (both in
    /// seconds since 1970). Among the pinned messages it is the room's:
    /// the message is found in the room, not in that view. One the
    /// message has already is put to that time. Returns whether there is
    /// a reminder of it now: none for a message without an id.
    pub fn remind(&mut self, of: &Conversation, event_id: &str, due: i64, now: i64) -> bool {
        if event_id.is_empty() {
            return false;
        }
        let thread = of
            .thread
            .as_deref()
            .filter(|thread| *thread != crate::matrix::PINNED_VIEW);
        self.reminders.set(&of.room, thread, event_id, due, now);
        // Its words, where it is made from the conversation shown (the
        // same id elsewhere would be another message).
        let shown = self.open_room.as_ref() == Some(&of.room) && self.open_thread == of.thread;
        let said = self
            .items
            .iter()
            .find(|item| shown && item.event_id == event_id)
            .map(|item| Said {
                sender: item.sender_name.clone(),
                text: crate::message::one_line(&crate::message::copy_text(item)),
            })
            .filter(|said| !said.text.is_empty());
        if let Some(said) = said {
            self.reminders.say(&of.room, event_id, said);
        }
        self.reminders_dirty = true;
        true
    }

    /// Put the reminder of this message to another time. Whether there
    /// is one.
    pub fn reschedule_reminder(&mut self, room: &RoomKey, event_id: &str, due: i64) -> bool {
        let changed = self.reminders.reschedule(room, event_id, due);
        self.reminders_dirty |= changed;
        changed
    }

    /// No reminder of this message any more. Whether there was one.
    pub fn dismiss_reminder(&mut self, room: &RoomKey, event_id: &str) -> bool {
        let changed = self.reminders.dismiss(room, event_id);
        self.reminders_dirty |= changed;
        changed
    }

    /// Why the message of a reminder in `room` cannot be gone to: its
    /// account does not run here (signed in elsewhere, left out at this
    /// start), or the room is not in the list (left on another device,
    /// or not listed yet). None where it can. A front end opens nothing
    /// for such a reminder and says this.
    pub fn reminder_gone(&self, room: &RoomKey) -> Option<&'static str> {
        if crate::accounts::split(&self.prefixes(), room).is_none() {
            Some(NOT_SIGNED_IN)
        } else if !self.rooms.iter().any(|entry| entry.id == *room) {
            Some(NOT_LISTED)
        } else {
            None
        }
    }

    /// The reminders, for a list of them: the one due first on top, so
    /// those whose time has come before the others. Every reminder kept
    /// is listed, also one whose message cannot be gone to (it says why,
    /// [`ReminderRow::gone`]): it is there to be dismissed.
    pub fn reminder_rows<Tz: TimeZone>(&self, now: &DateTime<Tz>) -> Vec<ReminderRow> {
        let several = self.accounts.len() > 1;
        let mut rows: Vec<ReminderRow> = self
            .reminders
            .iter()
            .map(|reminder| {
                let entry = self.rooms.iter().find(|entry| entry.id == reminder.room);
                let account = crate::accounts::split(&self.prefixes(), &reminder.room)
                    .and_then(|(account, _)| self.accounts.get(account))
                    .filter(|_| several)
                    .map(|account| account.label.clone())
                    .unwrap_or_default();
                // Only of the conversation the reminder was made in: the
                // same id shown elsewhere would be another message.
                let shown = self.open_room.as_ref() == Some(&reminder.room)
                    && (self.open_thread == reminder.thread
                        || self.open_thread.as_deref() == Some(crate::matrix::PINNED_VIEW));
                let text = self
                    .items
                    .iter()
                    .find(|item| shown && item.event_id == reminder.event_id)
                    .map(|item| crate::message::one_line(&crate::message::copy_text(item)))
                    // Else as it was when the reminder was made.
                    .or_else(|| reminder.said.as_ref().map(|said| said.text.clone()))
                    .unwrap_or_default();
                ReminderRow {
                    room: reminder.room.clone(),
                    thread: reminder.thread.clone(),
                    event_id: reminder.event_id.clone(),
                    account,
                    room_name: entry.map(|entry| entry.name.clone()).unwrap_or_default(),
                    is_dm: entry.is_some_and(|entry| entry.is_dm),
                    place: if reminder.thread.is_some() {
                        "in a thread".to_owned()
                    } else {
                        String::new()
                    },
                    when: due_line(reminder.due, now),
                    due: reminder.due <= now.timestamp(),
                    gone: self
                        .reminder_gone(&reminder.room)
                        .unwrap_or_default()
                        .to_owned(),
                    text,
                }
            })
            .collect();
        let due_of = |row: &ReminderRow| {
            self.reminders
                .get(&row.room, &row.event_id)
                .map_or(0, |reminder| reminder.due)
        };
        rows.sort_by(|a, b| {
            (due_of(a), &a.room, &a.event_id).cmp(&(due_of(b), &b.room, &b.event_id))
        });
        rows
    }

    /// How many reminders are due at `now` (seconds since 1970).
    pub fn reminders_due(&self, now: i64) -> usize {
        self.reminders.due(now).len()
    }

    /// The reminders still to come at `now`, the next ones first and
    /// [`ALARMS`] at most, as notifications a device is to show by
    /// itself at their times. None before the rooms are listed
    /// ([`ClientState::rooms_listed`]: there is no name to say them with
    /// yet, and what the device was handed last stays); an empty list
    /// where the preferences want no
    /// notifications. One whose room is not listed has none.
    pub fn reminder_alarms(&self, now: i64) -> Option<Vec<Alarm>> {
        if !self.rooms_listed() {
            return None;
        }
        if !self.prefs.notifications {
            return Some(Vec::new());
        }
        let mut alarms: Vec<Alarm> = self
            .reminders
            .iter()
            .filter(|reminder| reminder.due > now)
            .filter_map(|reminder| {
                let entry = self.rooms.iter().find(|entry| entry.id == reminder.room)?;
                Some(Alarm {
                    room: reminder.room.clone(),
                    thread: reminder.thread.clone(),
                    event_id: reminder.event_id.clone(),
                    at: reminder.due,
                    title: format!("Reminder: {}", entry.name),
                    body: match &reminder.said {
                        Some(said) if said.sender.is_empty() => said.text.clone(),
                        Some(said) => format!("{}: {}", said.sender, said.text),
                        None => format!("A message in {}.", entry.name),
                    },
                })
            })
            .collect();
        alarms.sort_by(|a, b| (a.at, &a.event_id).cmp(&(b.at, &b.event_id)));
        alarms.truncate(ALARMS);
        Some(alarms)
    }

    /// What to say about the reminders that came due and were not told
    /// yet; none where there is no such. Each front end asks this at its
    /// start and whenever its timer for the next one
    /// ([`Reminders::next_due`]) is up, and says the line once. Nothing
    /// is told before the rooms are listed ([`ClientState::rooms_listed`],
    /// right after the start): there is no name to say it with yet, and
    /// it is told then.
    pub fn reminders_told(&mut self, now: i64) -> Option<Told> {
        if !self.rooms_listed() {
            return None;
        }
        let news = self.reminders.take_due(now);
        let listed =
            |reminder: &Reminder| self.rooms.iter().find(|entry| entry.id == reminder.room);
        // The first that is due among those whose room is listed: where
        // a notification leads.
        let first = news.iter().find_map(listed);
        let line = match &news[..] {
            [] => return None,
            [_] => match first {
                Some(entry) => format!("Reminder: a message in {}.", entry.name),
                None => "Reminder: a message in a chat that is not listed.".to_owned(),
            },
            several => format!("{} reminders are due.", several.len()),
        };
        Some(Told {
            line,
            room: first.map(|entry| entry.id.clone()),
            notify: first.is_some() && self.prefs.notifications && !self.focused,
        })
    }

    /// Whether the rooms are listed, so that a reminder's room is either
    /// among them or not there at all: every account running has listed
    /// some, or (one may have none, or not start syncing) the start is
    /// [`NOTIFICATION_WARMUP`] past and some are listed.
    fn rooms_listed(&self) -> bool {
        let every = (0..self.accounts.len())
            .all(|account| self.rooms.iter().any(|entry| entry.account == account));
        !self.rooms.is_empty() && (every || self.started.elapsed() >= NOTIFICATION_WARMUP)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        accounts::Account,
        matrix::SyncStatus,
        model::{Item, RoomEntry},
    };
    use chrono::FixedOffset;

    /// A time in a zone two hours east of UTC.
    fn at(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(2 * 3600)
            .unwrap()
            .with_ymd_and_hms(year, month, day, hour, minute, 30)
            .unwrap()
    }

    /// The choices at `now` as (label, when).
    fn offered(now: &DateTime<FixedOffset>) -> Vec<(String, String)> {
        choices(now)
            .into_iter()
            .map(|choice| (choice.label, choice.when))
            .collect()
    }

    fn pair(label: &str, when: &str) -> (String, String) {
        (label.to_owned(), when.to_owned())
    }

    #[test]
    fn each_choice_means_its_time_in_the_afternoon() {
        // Tuesday, 15 December 2026, 14:20 and half a minute.
        let now = at(2026, 12, 15, 14, 20);
        assert_eq!(
            offered(&now),
            [
                pair("In an hour", "today 15:20"),
                pair("Later today", "today 17:00"),
                pair("Tomorrow morning", "tomorrow 9:00"),
                pair("Next week", "Mon 9:00"),
            ]
        );
        // The times themselves, to the second, in the zone handed in.
        assert_eq!(
            When::InAnHour.at(&now).unwrap(),
            at(2026, 12, 15, 15, 20).with_second(0).unwrap()
        );
        assert_eq!(
            When::LaterToday.at(&now).unwrap().to_rfc3339(),
            "2026-12-15T17:00:00+02:00"
        );
        assert_eq!(
            When::TomorrowMorning.at(&now).unwrap().to_rfc3339(),
            "2026-12-16T09:00:00+02:00"
        );
        assert_eq!(
            When::NextWeek.at(&now).unwrap().to_rfc3339(),
            "2026-12-21T09:00:00+02:00"
        );
        let keys: Vec<String> = choices(&now).into_iter().map(|choice| choice.key).collect();
        assert_eq!(keys, ["hour", "today", "tomorrow", "week"]);
        for when in When::ALL {
            assert_eq!(When::from_key(when.key()), Some(when));
        }
        assert_eq!(When::from_key("never"), None);
        // What a choice says is what its reminder says afterwards.
        let tomorrow = &choices(&now)[2];
        assert_eq!(due_line(tomorrow.due, &now), "tomorrow 9:00");
    }

    #[test]
    fn late_in_the_evening_nothing_is_later_today_and_an_hour_may_be_tomorrow() {
        // 20:59: three hours on, on the full hour, is 23:00.
        let now = at(2026, 12, 15, 20, 59);
        assert_eq!(offered(&now)[1], pair("Later today", "today 23:00"));
        // 21:00: that would be midnight, which is not today.
        let now = at(2026, 12, 15, 21, 0);
        assert_eq!(
            offered(&now),
            [
                pair("In an hour", "today 22:00"),
                pair("Tomorrow morning", "tomorrow 9:00"),
                pair("Next week", "Mon 9:00"),
            ]
        );
        // 23:40: in an hour is past midnight.
        let now = at(2026, 12, 15, 23, 40);
        assert_eq!(
            offered(&now),
            [
                pair("In an hour", "tomorrow 0:40"),
                pair("Tomorrow morning", "tomorrow 9:00"),
                pair("Next week", "Mon 9:00"),
            ]
        );
        // Half past midnight: tomorrow is the next calendar day.
        let now = at(2026, 12, 16, 0, 30);
        assert_eq!(
            When::TomorrowMorning.at(&now).unwrap().to_rfc3339(),
            "2026-12-17T09:00:00+02:00"
        );
        assert_eq!(offered(&now)[1], pair("Later today", "today 3:00"));
    }

    #[test]
    fn next_week_is_the_next_monday_over_a_month_s_and_a_year_s_end() {
        // On a Monday: the one seven days on.
        let monday = at(2026, 12, 21, 8, 0);
        assert_eq!(
            When::NextWeek.at(&monday).unwrap().to_rfc3339(),
            "2026-12-28T09:00:00+02:00"
        );
        // Seven days on, the weekday alone would be taken for today's.
        assert_eq!(offered(&monday)[3], pair("Next week", "Mon 28 Dec, 9:00"));
        // On a Sunday: the day after, which tomorrow morning is too.
        let sunday = at(2026, 12, 20, 12, 0);
        assert_eq!(
            When::NextWeek.at(&sunday),
            When::TomorrowMorning.at(&sunday)
        );
        // New Year's Eve, a Thursday: Monday 4 January.
        let eve = at(2026, 12, 31, 23, 30);
        assert_eq!(
            offered(&eve),
            [
                pair("In an hour", "tomorrow 0:30"),
                pair("Tomorrow morning", "tomorrow 9:00"),
                pair("Next week", "Mon 9:00"),
            ]
        );
        assert_eq!(
            When::NextWeek.at(&eve).unwrap().to_rfc3339(),
            "2027-01-04T09:00:00+02:00"
        );
    }

    #[test]
    fn when_one_is_due_is_said_by_the_day_it_is_looked_at() {
        let due = at(2026, 12, 15, 14, 0).with_second(0).unwrap().timestamp();
        // Before its time.
        assert_eq!(due_line(due, &at(2026, 12, 15, 9, 0)), "today 14:00");
        assert_eq!(due_line(due, &at(2026, 12, 14, 23, 0)), "tomorrow 14:00");
        assert_eq!(due_line(due, &at(2026, 12, 12, 9, 0)), "Tue 14:00");
        assert_eq!(due_line(due, &at(2026, 12, 1, 9, 0)), "Tue 15 Dec, 14:00");
        // From its minute on.
        assert_eq!(due_line(due, &at(2026, 12, 15, 14, 0)), "due since 14:00");
        assert_eq!(due_line(due, &at(2026, 12, 15, 23, 59)), "due since 14:00");
        // After a change of the day.
        assert_eq!(
            due_line(due, &at(2026, 12, 16, 0, 1)),
            "due since yesterday 14:00"
        );
        assert_eq!(
            due_line(due, &at(2026, 12, 20, 0, 1)),
            "due since Tue 15 Dec, 14:00"
        );
        assert_eq!(
            due_line(due, &at(2027, 1, 2, 0, 1)),
            "due since Tue 15 Dec 2026, 14:00"
        );
        // The zone handed in says which day it is.
        let west = FixedOffset::west_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 15, 1, 0, 0)
            .unwrap();
        assert_eq!(due_line(due, &west), "today 4:00");
    }

    /// What `text` is read as at `now`: the time, as RFC 3339.
    fn read_as(text: &str, now: &DateTime<FixedOffset>) -> Result<String, String> {
        let typed = typed(text, now)?;
        Ok(now
            .timezone()
            .timestamp_opt(typed.due, 0)
            .unwrap()
            .to_rfc3339())
    }

    fn time(at: &str) -> Result<String, String> {
        Ok(format!("{at}:00+02:00"))
    }

    #[test]
    fn a_time_of_day_alone_is_today_s_while_it_is_to_come_and_tomorrow_s_after() {
        // Tuesday, 15 December 2026, 14:20 and half a minute.
        let now = at(2026, 12, 15, 14, 20);
        assert_eq!(read_as("15:30", &now), time("2026-12-15T15:30"));
        assert_eq!(read_as("14:21", &now), time("2026-12-15T14:21"));
        // The minute that began is past by its seconds.
        assert_eq!(read_as("14:20", &now), time("2026-12-16T14:20"));
        assert_eq!(read_as("9:05", &now), time("2026-12-16T09:05"));
        assert_eq!(read_as("09:05", &now), time("2026-12-16T09:05"));
        assert_eq!(read_as("7:00", &now), time("2026-12-16T07:00"));
        assert_eq!(read_as("0:00", &now), time("2026-12-16T00:00"));
        // What it is read as is said as a choice says its time.
        assert_eq!(typed("15:30", &now).unwrap().when, "today 15:30");
        assert_eq!(typed("9:05", &now).unwrap().when, "tomorrow 9:05");
        // Before that time of day, on the same day.
        let morning = at(2026, 12, 15, 6, 0);
        assert_eq!(read_as("7:00", &morning), time("2026-12-15T07:00"));
        // Capitals and spaces count for nothing.
        assert_eq!(read_as("   15:30  ", &now), time("2026-12-15T15:30"));
    }

    #[test]
    fn a_day_alone_is_nine_in_the_morning_and_a_day_and_a_time_go_in_either_order() {
        let now = at(2026, 12, 15, 14, 20);
        for day in ["2026-12-24", "24.12.2026", "24.12.26", "24.12.", "24.12"] {
            assert_eq!(read_as(day, &now), time("2026-12-24T09:00"), "{day}");
            for text in [
                format!("{day} 15:30"),
                format!("15:30 {day}"),
                format!("  {day}   15:30 "),
                format!("{day}, 15:30"),
                format!("{day} at 15:30"),
            ] {
                assert_eq!(read_as(&text, &now), time("2026-12-24T15:30"), "{text}");
            }
        }
        assert_eq!(read_as("2026-12-24T15:30", &now), time("2026-12-24T15:30"));
        assert_eq!(read_as("2026-12-24t9:05", &now), time("2026-12-24T09:05"));
        assert_eq!(read_as("1.3.2027", &now), time("2027-03-01T09:00"));
        assert_eq!(read_as("2027-3-1 8:00", &now), time("2027-03-01T08:00"));
        assert_eq!(
            typed("24.12. 15:30", &now).unwrap().when,
            "Thu 24 Dec, 15:30"
        );
        assert_eq!(
            typed("1.3.2027", &now).unwrap().when,
            "Mon 1 Mar 2027, 9:00"
        );
        // Today and tomorrow by their names.
        assert_eq!(read_as("tomorrow", &now), time("2026-12-16T09:00"));
        assert_eq!(read_as("Tomorrow 7:30", &now), time("2026-12-16T07:30"));
        assert_eq!(read_as("7:30 TOMORROW", &now), time("2026-12-16T07:30"));
        assert_eq!(read_as("today 18:00", &now), time("2026-12-15T18:00"));
        assert_eq!(
            read_as("today", &at(2026, 12, 15, 6, 0)),
            time("2026-12-15T09:00")
        );
    }

    #[test]
    fn a_weekday_is_the_next_such_day_and_never_today() {
        // A Tuesday.
        let now = at(2026, 12, 15, 14, 20);
        for (names, day) in [
            (&["wed", "Wednesday"][..], "2026-12-16"),
            (&["thu", "thur", "thurs", "THURSDAY"], "2026-12-17"),
            (&["fri", "Friday"], "2026-12-18"),
            (&["sat", "saturday"], "2026-12-19"),
            (&["sun", "Sunday"], "2026-12-20"),
            (&["mon", "monday"], "2026-12-21"),
            // Today's weekday is next week's, also early in the morning
            // and with a time that is still to come.
            (&["tue", "tues", "Tuesday"], "2026-12-22"),
        ] {
            for name in names {
                assert_eq!(read_as(name, &now), time(&format!("{day}T09:00")), "{name}");
                assert_eq!(
                    read_as(&format!("{name} 18:00"), &now),
                    time(&format!("{day}T18:00")),
                    "{name}"
                );
                assert_eq!(
                    read_as(&format!("18:00 {name}"), &now),
                    time(&format!("{day}T18:00")),
                    "{name}"
                );
            }
        }
        assert_eq!(
            read_as("tue 8:00", &at(2026, 12, 15, 0, 5)),
            time("2026-12-22T08:00")
        );
        assert_eq!(typed("fri 15:30", &now).unwrap().when, "Fri 15:30");
        assert_eq!(typed("tue", &now).unwrap().when, "Tue 22 Dec, 9:00");
    }

    #[test]
    fn a_day_without_a_year_is_the_next_one_whose_time_is_to_come() {
        // Before that day of the year: this year's.
        let before = at(2026, 12, 15, 14, 20);
        assert_eq!(read_as("24.12.", &before), time("2026-12-24T09:00"));
        // On it, before and after the time: this year's, then next year's.
        let on = at(2026, 12, 24, 14, 20);
        assert_eq!(read_as("24.12. 15:30", &on), time("2026-12-24T15:30"));
        assert_eq!(read_as("24.12. 14:00", &on), time("2027-12-24T14:00"));
        assert_eq!(read_as("24.12.", &on), time("2027-12-24T09:00"));
        assert_eq!(
            read_as("24.12", &at(2026, 12, 24, 8, 0)),
            time("2026-12-24T09:00")
        );
        // After it: next year's, and it says the year.
        let after = at(2026, 12, 27, 10, 0);
        assert_eq!(read_as("24.12.", &after), time("2027-12-24T09:00"));
        assert_eq!(
            typed("24.12. 15:30", &after).unwrap().when,
            "Fri 24 Dec 2027, 15:30"
        );
        assert_eq!(read_as("3.1.", &after), time("2027-01-03T09:00"));
        // A 29 February: the next year that has one.
        assert_eq!(read_as("29.2.", &before), time("2028-02-29T09:00"));
        assert_eq!(
            read_as("29.2. 7:00", &at(2028, 2, 29, 8, 0)),
            time("2032-02-29T07:00")
        );
    }

    #[test]
    fn midnight_and_the_year_s_end_change_the_day_that_is_meant() {
        // New Year's Eve, a Thursday, half past eleven at night.
        let eve = at(2026, 12, 31, 23, 30);
        assert_eq!(read_as("23:45", &eve), time("2026-12-31T23:45"));
        assert_eq!(read_as("0:15", &eve), time("2027-01-01T00:15"));
        assert_eq!(read_as("tomorrow", &eve), time("2027-01-01T09:00"));
        assert_eq!(read_as("fri", &eve), time("2027-01-01T09:00"));
        assert_eq!(read_as("thu 10:00", &eve), time("2027-01-07T10:00"));
        assert_eq!(read_as("1.1.", &eve), time("2027-01-01T09:00"));
        assert_eq!(read_as("31.12. 23:00", &eve), time("2027-12-31T23:00"));
        assert_eq!(typed("0:15", &eve).unwrap().when, "tomorrow 0:15");
        // Right after midnight, "today" is the new day.
        let night = at(2027, 1, 1, 0, 5);
        assert_eq!(read_as("today", &night), time("2027-01-01T09:00"));
        assert_eq!(read_as("0:04", &night), time("2027-01-02T00:04"));
        assert_eq!(read_as("0:10", &night), time("2027-01-01T00:10"));
        // The zone handed in says which day it is.
        let west = FixedOffset::west_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 30, 22, 0, 0)
            .unwrap();
        assert_eq!(
            read_as("tomorrow 7:00", &west).unwrap(),
            "2026-12-31T07:00:00-08:00"
        );
    }

    #[test]
    fn what_is_past_what_does_not_exist_and_what_is_no_time_is_refused_in_a_sentence() {
        let now = at(2026, 12, 15, 14, 20);
        let refused = |text: &str| typed(text, &now).expect_err(text);
        // Past: said with the time it was read as.
        assert_eq!(
            refused("today 9:00"),
            "That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00."
        );
        assert_eq!(
            refused("today"),
            "That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00."
        );
        assert_eq!(
            refused("14.12.2026 18:00"),
            "That is past: yesterday 18:00. Type a time still to come, like 15:30 or tomorrow 9:00."
        );
        assert_eq!(
            refused("2025-12-24"),
            "That is past: Wed 24 Dec 2025, 9:00. Type a time still to come, like 15:30 or tomorrow 9:00."
        );
        assert_eq!(
            refused("15.12.2026"),
            "That is past: today 9:00. Type a time still to come, like 15:30 or tomorrow 9:00."
        );
        // Days and times there are none of.
        assert_eq!(
            refused("30.2."),
            "No such day: 30.2. Type a date like 24.12. or 2026-12-24."
        );
        assert_eq!(
            refused("30.02 15:30"),
            "No such day: 30.2. Type a date like 24.12. or 2026-12-24."
        );
        assert_eq!(
            refused("29.2.2027"),
            "No such day: 29.2.2027. Type a date like 24.12. or 2026-12-24."
        );
        assert_eq!(
            refused("2027-13-01"),
            "No such day: 1.13.2027. Type a date like 24.12. or 2026-12-24."
        );
        assert_eq!(
            refused("0.5."),
            "No such day: 0.5. Type a date like 24.12. or 2026-12-24."
        );
        assert_eq!(
            refused("25:00"),
            "No such time: 25:00. Type one like 9:05 or 15:30."
        );
        assert_eq!(
            refused("tomorrow 12:60"),
            "No such time: 12:60. Type one like 9:05 or 15:30."
        );
        // Nothing, nonsense, half a time, two times, two days, and what
        // other people's text might hold.
        for text in [
            "",
            "   ",
            "soon",
            "15",
            "15:3",
            "15:300",
            "1530",
            ":30",
            "15:30 16:30",
            "tomorrow fri",
            "tomorrow 9:00 please",
            "24.12.2026.1",
            "24.12.202",
            "24..",
            "2026-12",
            "26-12-24",
            "-1.5.",
            "１５:３０",
            "15:30\u{202e}",
            "99999999999999999999:00",
            "at",
        ] {
            assert_eq!(
                refused(text),
                "Not read as a time. Type one like 15:30, tomorrow 9:00 or 24.12. 15:30.",
                "{text:?}"
            );
        }
        // Far ahead is not refused: it says its year.
        assert_eq!(
            typed("1.1.2100 0:00", &now).unwrap().when,
            "Fri 1 Jan 2100, 0:00"
        );
    }

    /// A zone whose clocks go from 2:00 to 3:00 on 28 March 2027 and
    /// back from 3:00 to 2:00 on 31 October: one hour east of UTC in
    /// winter, two in summer.
    #[derive(Clone, Copy, Debug)]
    struct Clocks;

    impl Clocks {
        fn hours(east: i32) -> FixedOffset {
            FixedOffset::east_opt(east * 3600).unwrap()
        }

        fn at(date: (u32, u32), time: (u32, u32)) -> NaiveDateTime {
            NaiveDate::from_ymd_opt(2027, date.0, date.1)
                .unwrap()
                .and_hms_opt(time.0, time.1, 0)
                .unwrap()
        }
    }

    impl TimeZone for Clocks {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            Clocks
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> LocalResult<FixedOffset> {
            self.offset_from_local_datetime(&local.and_time(NaiveTime::MIN))
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> LocalResult<FixedOffset> {
            let (winter, summer) = (Self::hours(1), Self::hours(2));
            if *local < Self::at((3, 28), (2, 0)) || *local >= Self::at((10, 31), (3, 0)) {
                LocalResult::Single(winter)
            } else if *local < Self::at((3, 28), (3, 0)) {
                LocalResult::None
            } else if *local < Self::at((10, 31), (2, 0)) {
                LocalResult::Single(summer)
            } else {
                LocalResult::Ambiguous(summer, winter)
            }
        }

        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_time(NaiveTime::MIN))
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            let summer = *utc >= Self::at((3, 28), (1, 0)) && *utc < Self::at((10, 31), (1, 0));
            Self::hours(if summer { 2 } else { 1 })
        }
    }

    #[test]
    fn a_time_the_clocks_leave_out_is_refused_and_one_they_have_twice_is_the_earlier() {
        let saturday = Clocks.with_ymd_and_hms(2027, 3, 27, 12, 0, 0).unwrap();
        let left_out = "The clocks leave 2:30 out on that day. Type another time, like 15:30 or tomorrow 9:00.";
        assert_eq!(typed("tomorrow 2:30", &saturday), Err(left_out.to_owned()));
        assert_eq!(typed("28.3. 2:30", &saturday), Err(left_out.to_owned()));
        assert_eq!(typed("sun 2:30", &saturday), Err(left_out.to_owned()));
        // A time alone: today's 2:30 is past, and tomorrow's is the one
        // the clocks skip.
        assert_eq!(typed("2:30", &saturday), Err(left_out.to_owned()));
        // The hours around it are there, an hour apart.
        let before = typed("tomorrow 1:59", &saturday).unwrap();
        let after = typed("tomorrow 3:00", &saturday).unwrap();
        assert_eq!(after.due - before.due, 60);
        assert_eq!(after.when, "tomorrow 3:00");
        // In autumn 2:30 comes twice: the first, in summer time.
        let autumn = Clocks.with_ymd_and_hms(2027, 10, 30, 12, 0, 0).unwrap();
        let twice = typed("tomorrow 2:30", &autumn).unwrap();
        assert_eq!(
            Clocks.timestamp_opt(twice.due, 0).unwrap().to_rfc3339(),
            "2027-10-31T02:30:00+02:00"
        );
        // Between the two, the second is still to come.
        let between = Clocks
            .from_local_datetime(&Clocks::at((10, 31), (2, 45)))
            .earliest()
            .unwrap();
        let second = typed("2:30", &between).unwrap();
        assert_eq!(
            Clocks.timestamp_opt(second.due, 0).unwrap().to_rfc3339(),
            "2027-10-31T02:30:00+01:00"
        );
    }

    #[test]
    fn a_time_the_clocks_leave_out_on_a_day_that_is_not_meant_is_no_matter() {
        let to_hours = |due: i64| Clocks.timestamp_opt(due, 0).unwrap().to_rfc3339();
        // On the day of the change, after it: 2:30 is tomorrow's.
        let sunday = Clocks.with_ymd_and_hms(2027, 3, 28, 12, 0, 0).unwrap();
        assert_eq!(
            to_hours(typed("2:30", &sunday).unwrap().due),
            "2027-03-29T02:30:00+02:00"
        );
        // Its date without a year, once it is past: next year's.
        assert_eq!(
            to_hours(typed("28.3. 2:30", &sunday).unwrap().due),
            "2028-03-28T02:30:00+01:00"
        );
        // Before the change on that day it is the one meant.
        let night = Clocks.with_ymd_and_hms(2027, 3, 28, 1, 0, 0).unwrap();
        assert!(typed("2:30", &night).is_err());
        assert!(typed("28.3. 2:30", &night).is_err());
    }

    #[test]
    fn in_an_hour_is_there_when_the_clocks_show_that_hour_twice() {
        let before = Clocks
            .from_local_datetime(&Clocks::at((10, 31), (1, 30)))
            .single()
            .unwrap()
            + Duration::seconds(30);
        let at = When::InAnHour.at(&before).unwrap();
        assert_eq!(at.to_rfc3339(), "2027-10-31T02:30:00+02:00");
        let between = Clocks
            .from_local_datetime(&Clocks::at((10, 31), (2, 10)))
            .latest()
            .unwrap();
        assert_eq!(
            When::InAnHour.at(&between).unwrap().to_rfc3339(),
            "2027-10-31T03:10:00+01:00"
        );
    }

    #[test]
    fn the_clock_reads_a_typed_time_at_its_moment() {
        let clock = Clock::At(at(2026, 12, 15, 14, 20));
        assert_eq!(
            clock.typed("fri 15:30"),
            Ok(Typed {
                due: at(2026, 12, 18, 15, 30).with_second(0).unwrap().timestamp(),
                when: "Fri 15:30".to_owned(),
            })
        );
        assert!(clock.typed("friday-ish").is_err());
        assert_eq!(clock.today(), "2026-12-15");
        // A picker's value for a day and time is read as it is.
        assert_eq!(
            clock
                .typed(&format!("{}T18:05", clock.today()))
                .unwrap()
                .when,
            "today 18:05"
        );
    }

    fn key(room: &str) -> RoomKey {
        RoomKey::from(room)
    }

    #[test]
    fn a_message_has_one_reminder_and_setting_it_again_puts_it_to_another_time() {
        let mut reminders = Reminders::default();
        reminders.set(&key("!a"), Some("$root"), "$1", 500, 100);
        reminders.set(&key("!a"), None, "$2", 300, 100);
        // The same id in another account's room is another message.
        reminders.set(&key("work/!a"), None, "$1", 400, 100);
        assert_eq!(reminders.len(), 3);
        // Again, later and from the room's own conversation: the one it
        // has, with the new time; made and shown where it was.
        reminders.set(&key("!a"), None, "$1", 900, 200);
        assert_eq!(reminders.len(), 3);
        assert_eq!(
            reminders.get(&key("!a"), "$1"),
            Some(&Reminder {
                room: key("!a"),
                thread: Some("$root".into()),
                event_id: "$1".into(),
                due: 900,
                made: 100,
                said: None,
            })
        );
        assert!(reminders.reschedule(&key("!a"), "$2", 350));
        assert!(!reminders.reschedule(&key("!a"), "$none", 350));
        assert_eq!(reminders.get(&key("!a"), "$2").unwrap().due, 350);
        assert_eq!(reminders.next_due(0), Some(350));
        assert_eq!(reminders.next_due(350), Some(400));
        assert_eq!(reminders.next_due(900), None);
    }

    #[test]
    fn the_due_ones_are_told_once_and_again_after_another_time_came() {
        let mut reminders = Reminders::default();
        reminders.set(&key("!a"), None, "$late", 300, 100);
        reminders.set(&key("!a"), None, "$early", 200, 100);
        reminders.set(&key("!b"), None, "$later", 900, 100);
        assert!(reminders.take_due(199).is_empty());
        // Due from its second on; the one due longest first.
        let ids = |due: Vec<Reminder>| -> Vec<String> {
            due.into_iter().map(|reminder| reminder.event_id).collect()
        };
        assert_eq!(ids(reminders.take_due(200)), ["$early"]);
        assert_eq!(ids(reminders.take_due(400)), ["$late"]);
        // Told: not again, though they stay due.
        assert!(reminders.take_due(500).is_empty());
        assert_eq!(reminders.due(500).len(), 2);
        // Put to another time: told when that has come.
        assert!(reminders.reschedule(&key("!a"), "$early", 600));
        assert_eq!(reminders.due(500).len(), 1);
        assert!(reminders.take_due(599).is_empty());
        assert_eq!(ids(reminders.take_due(600)), ["$early"]);
        // Dismissed: gone, and a new one of the message is told anew.
        assert!(reminders.dismiss(&key("!a"), "$early"));
        assert!(!reminders.dismiss(&key("!a"), "$early"));
        assert_eq!(reminders.len(), 2);
        reminders.set(&key("!a"), None, "$early", 650, 640);
        assert_eq!(ids(reminders.take_due(700)), ["$early"]);
        // What was told is this run's: as read at the next start, the
        // due ones are told again.
        let kept = serde_json::to_string(&reminders).unwrap();
        let mut next_run: Reminders = serde_json::from_str(&kept).unwrap();
        assert_eq!(ids(next_run.take_due(700)), ["$late", "$early"]);
    }

    #[test]
    fn the_file_names_the_message_and_the_times_and_holds_no_words() {
        let mut reminders = Reminders::default();
        reminders.set(&key("work/!a"), Some("$root"), "$1", 500, 100);
        reminders.set(&key("!b"), None, "$2", 300, 200);
        assert_eq!(
            serde_json::to_value(&reminders).unwrap(),
            serde_json::json!({
                "version": 1,
                "reminders": [
                    {"room": "work/!a", "thread": "$root", "event_id": "$1", "due": 500, "made": 100},
                    {"room": "!b", "event_id": "$2", "due": 300, "made": 200},
                ],
            })
        );
        let read = Reminders::read(&serde_json::to_vec(&reminders).unwrap());
        assert_eq!(read, reminders);
    }

    #[test]
    fn a_damaged_file_or_one_of_another_shape_reads_as_what_it_has_of_reminders() {
        // Nothing, no JSON, another type, half a file.
        for text in [
            "",
            "not json",
            "[1, 2]",
            "\"reminders\"",
            r#"{"reminders": [{"room": "!a""#,
        ] {
            assert!(Reminders::read(text.as_bytes()).is_empty(), "{text}");
        }
        // A later build's shape: what is a reminder is read, with fields
        // this build does not know; the rest is passed over.
        let read = Reminders::read(
            br#"{
                "version": 7,
                "synced": true,
                "reminders": [
                    {"room": "!a", "event_id": "$1", "due": 500, "made": 100, "note": "x"},
                    {"room": "!a", "event_id": "$2", "due": "tomorrow", "made": 100},
                    {"room": "!a", "due": 500, "made": 100},
                    {"room": "", "event_id": "$3", "due": 500, "made": 100},
                    {"room": "!a", "event_id": "", "due": 500, "made": 100},
                    "a reminder",
                    {"room": "!a", "event_id": "$1", "due": 700, "made": 100}
                ]
            }"#,
        );
        // One per message: of two, the later one.
        assert_eq!(read.len(), 1);
        assert_eq!(read.get(&key("!a"), "$1").unwrap().due, 700);
        // "reminders" as something else.
        assert!(Reminders::read(br#"{"reminders": {"!a": 1}}"#).is_empty());
        // Inside another file (the terminal's state.json), a damaged
        // part does not cost the rest.
        #[derive(Deserialize)]
        struct Around {
            #[serde(default)]
            reminders: Reminders,
            other: u32,
        }
        let around: Around = serde_json::from_str(r#"{"reminders": 12, "other": 3}"#).unwrap();
        assert!(around.reminders.is_empty());
        assert_eq!(around.other, 3);
        let around: Around = serde_json::from_str(r#"{"other": 4}"#).unwrap();
        assert!(around.reminders.is_empty());
        assert_eq!(around.other, 4);
    }

    #[test]
    fn only_some_rooms_reminders_are_kept_and_others_added() {
        let mut reminders = Reminders::default();
        reminders.set(&key("!a"), None, "$1", 500, 100);
        reminders.set(&key("work/!b"), None, "$2", 500, 100);
        reminders.retain_rooms(|room| room.as_str().starts_with("work/"));
        assert_eq!(reminders.len(), 1);
        let mut more = Reminders::default();
        more.set(&key("work/!b"), None, "$2", 800, 100);
        more.set(&key("!c"), None, "$3", 500, 100);
        reminders.extend(more);
        assert_eq!(reminders.len(), 2);
        assert_eq!(reminders.get(&key("work/!b"), "$2").unwrap().due, 800);
    }

    fn account(profile: &str, label: &str) -> Account {
        Account {
            profile: profile.into(),
            label: label.into(),
            user_id: format!("@me:{profile}"),
            own_name: None,
            sync: SyncStatus::Online,
            verified: None,
            iserv: false,
        }
    }

    fn room(id: &str, name: &str, account: usize) -> RoomEntry {
        RoomEntry {
            id: id.into(),
            name: name.into(),
            account,
            ..RoomEntry::default()
        }
    }

    /// Two accounts, "Lunch" on each and "Attic" on the first.
    fn state() -> ClientState {
        let mut state = ClientState::new(vec![account("default", "home"), account("work", "Work")]);
        state.rooms = vec![
            room("!z", "Lunch", 0),
            room("!a", "Attic", 0),
            room("work/!z", "Lunch", 1),
        ];
        state
    }

    #[test]
    fn a_reminder_is_made_for_the_conversation_shown_and_changes_are_to_be_saved() {
        let mut state = state();
        state.open(&key("!z"));
        // A message the server does not know yet has no id: none.
        let shown = state.conversation().unwrap();
        assert!(!state.remind(&shown, "", 500, 100));
        assert!(!state.reminders_dirty);
        assert!(state.remind(&shown, "$1", 500, 100));
        assert!(std::mem::take(&mut state.reminders_dirty));
        // In a thread: with the thread.
        state.enter_thread("$root");
        let shown = state.conversation().unwrap();
        assert!(state.remind(&shown, "$2", 600, 100));
        // Among the pinned messages: the room's.
        state.enter_thread(crate::matrix::PINNED_VIEW);
        let shown = state.conversation().unwrap();
        assert!(state.remind(&shown, "$3", 700, 100));
        let threads: Vec<Option<String>> = state
            .reminders
            .iter()
            .map(|reminder| reminder.thread.clone())
            .collect();
        assert_eq!(threads, [None, Some("$root".to_owned()), None]);
        state.reminders_dirty = false;
        // Another time, and gone: each is to be saved, nothing is not.
        assert!(state.reschedule_reminder(&key("!z"), "$1", 900));
        assert!(std::mem::take(&mut state.reminders_dirty));
        assert!(!state.reschedule_reminder(&key("!a"), "$1", 900));
        assert!(!state.dismiss_reminder(&key("!a"), "$1"));
        assert!(!state.reminders_dirty);
        assert!(state.dismiss_reminder(&key("!z"), "$1"));
        assert!(std::mem::take(&mut state.reminders_dirty));
        assert_eq!(state.reminders.len(), 2);
    }

    #[test]
    fn the_list_says_account_room_place_and_time_the_due_ones_first() {
        let mut state = state();
        let now = at(2026, 12, 15, 14, 20);
        let secs = |hour, minute| at(2026, 12, 15, hour, minute).timestamp();
        state
            .reminders
            .set(&key("work/!z"), None, "$w", secs(18, 0), 1);
        state
            .reminders
            .set(&key("!z"), Some("$root"), "$t", secs(9, 0), 1);
        state.reminders.set(&key("!a"), None, "$a", secs(14, 20), 1);
        // An account that does not run here, and a room not listed.
        state
            .reminders
            .set(&key("old/!q"), None, "$o", secs(8, 0), 1);
        state
            .reminders
            .set(&key("!gone"), None, "$g", secs(23, 0), 1);
        let rows = state.reminder_rows(&now);
        let said: Vec<(&str, &str, &str, &str, &str, bool)> = rows
            .iter()
            .map(|row| {
                (
                    row.room_name.as_str(),
                    row.account.as_str(),
                    row.place.as_str(),
                    row.when.as_str(),
                    row.gone.as_str(),
                    row.due,
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("", "", "", "due since 8:00", NOT_SIGNED_IN, true),
                ("Lunch", "home", "in a thread", "due since 9:00", "", true),
                ("Attic", "home", "", "due since 14:20", "", true),
                ("Lunch", "Work", "", "today 18:00", "", false),
                ("", "home", "", "today 23:00", NOT_LISTED, false),
            ]
        );
        assert_eq!(state.reminders_due(now.timestamp()), 3);
        assert_eq!(rows[1].thread.as_deref(), Some("$root"));
        assert_eq!(rows[1].event_id, "$t");
        // No words of any message: none is loaded for the list.
        assert!(rows.iter().all(|row| row.text.is_empty()));

        // One account: its label says nothing.
        let mut alone = ClientState::new(vec![account("default", "home")]);
        alone.rooms = vec![room("!z", "Lunch", 0)];
        alone.reminders.set(&key("!z"), None, "$1", secs(18, 0), 1);
        assert_eq!(alone.reminder_rows(&now)[0].account, "");
    }

    #[test]
    fn a_message_s_words_show_only_where_it_is_loaded_in_the_conversation_shown() {
        let mut state = state();
        let now = at(2026, 12, 15, 14, 20);
        state.reminders.set(&key("!z"), None, "$1", 500, 1);
        state.reminders.set(&key("!z"), Some("$root"), "$2", 600, 1);
        state.reminders.set(&key("!a"), None, "$1", 700, 1);
        let item = |event_id: &str, body: &str| Item {
            key: event_id.into(),
            event_id: event_id.into(),
            body: body.into(),
            ..Item::default()
        };
        let texts = |state: &ClientState| -> Vec<String> {
            state
                .reminder_rows(&now)
                .into_iter()
                .map(|row| row.text)
                .collect()
        };
        state.open(&key("!z"));
        state.items = vec![item("$1", "# Bring\nthe **cake**"), item("$2", "elsewhere")];
        // The room's own: its message in one line; the thread's message
        // is not this conversation's, nor the other room's of the id.
        assert_eq!(texts(&state), ["Bring the cake", "", ""]);
        state.enter_thread("$root");
        state.items = vec![item("$2", "in the thread")];
        assert_eq!(texts(&state), ["", "in the thread", ""]);
    }

    #[test]
    fn a_reminder_keeps_who_wrote_its_message_and_what_for_the_device_to_say() {
        let mut state = state();
        state.open(&key("!z"));
        let mut cake = Item {
            event_id: "$1".into(),
            body: "# Bring\nthe **cake**".into(),
            ..Item::default()
        };
        cake.sender_name = "Amy".into();
        state.items = vec![cake];
        let shown = state.conversation().unwrap();
        // One that is loaded, and one that is not.
        assert!(state.remind(&shown, "$1", 500, 100));
        assert!(state.remind(&shown, "$2", 600, 100));
        let said = |state: &ClientState, id: &str| {
            state.reminders.get(&key("!z"), id).unwrap().said.clone()
        };
        assert_eq!(
            said(&state, "$1"),
            Some(Said {
                sender: "Amy".into(),
                text: "Bring the cake".into()
            })
        );
        assert_eq!(said(&state, "$2"), None);
        // Another time leaves it; the file brings it back.
        assert!(state.reschedule_reminder(&key("!z"), "$1", 700));
        let file = serde_json::to_vec(&state.reminders).unwrap();
        assert_eq!(
            Reminders::read(&file).get(&key("!z"), "$1").unwrap().said,
            said(&state, "$1")
        );
        // The device says it, with the room's name; the other one only
        // where it is.
        let alarms = state.reminder_alarms(200).unwrap();
        let told: Vec<(&str, &str, &str)> = alarms
            .iter()
            .map(|alarm| {
                (
                    alarm.event_id.as_str(),
                    alarm.title.as_str(),
                    alarm.body.as_str(),
                )
            })
            .collect();
        assert_eq!(
            told,
            [
                ("$2", "Reminder: Lunch", "A message in Lunch."),
                ("$1", "Reminder: Lunch", "Amy: Bring the cake"),
            ]
        );
        // The list says the words also where the message is not loaded.
        state.close();
        let rows = state.reminder_rows(&at(2026, 12, 15, 14, 20));
        assert!(rows.iter().any(|row| row.text == "Bring the cake"));
        // No notifications wanted: none to say; before the rooms: unknown.
        state.prefs.notifications = false;
        assert_eq!(state.reminder_alarms(200), Some(Vec::new()));
        state.rooms.clear();
        assert_eq!(state.reminder_alarms(200), None);
    }

    #[test]
    fn what_cannot_be_gone_to_says_why() {
        let state = state();
        assert_eq!(state.reminder_gone(&key("!z")), None);
        assert_eq!(state.reminder_gone(&key("work/!z")), None);
        assert_eq!(state.reminder_gone(&key("!left")), Some(NOT_LISTED));
        assert_eq!(state.reminder_gone(&key("work/!left")), Some(NOT_LISTED));
        assert_eq!(state.reminder_gone(&key("old/!z")), Some(NOT_SIGNED_IN));
        // Without the account that has no prefix, a plain id is nobody's.
        let mut state = ClientState::new(vec![account("work", "Work")]);
        state.rooms = vec![room("work/!z", "Lunch", 0)];
        assert_eq!(state.reminder_gone(&key("!z")), Some(NOT_SIGNED_IN));
    }

    #[test]
    fn what_came_due_is_said_once_by_its_room_s_name_or_by_how_many() {
        let mut state = state();
        state.reminders.set(&key("!a"), None, "$1", 200, 1);
        state.reminders.set(&key("!z"), None, "$2", 300, 1);
        state.reminders.set(&key("work/!z"), None, "$3", 300, 1);
        state.reminders.set(&key("old/!q"), None, "$4", 400, 1);
        assert_eq!(state.reminders_told(100), None);
        assert_eq!(
            state.reminders_told(200),
            Some(Told {
                line: "Reminder: a message in Attic.".into(),
                room: Some(key("!a")),
                // The user is looking at mothrix.
                notify: false,
            })
        );
        assert_eq!(state.reminders_told(250), None);
        assert_eq!(
            state.reminders_told(300),
            Some(Told {
                line: "2 reminders are due.".into(),
                // The first of them leads.
                room: Some(key("!z")),
                notify: false,
            })
        );
        // One of a room that is not listed: said without a name, and
        // leading nowhere.
        assert_eq!(
            state.reminders_told(400),
            Some(Told {
                line: "Reminder: a message in a chat that is not listed.".into(),
                room: None,
                notify: false,
            })
        );
        assert_eq!(state.reminders_told(500), None);
        // Looking elsewhere, the desktop is told of one with a room,
        // where the preferences want notifications at all.
        state.focused = false;
        state.reminders.set(&key("!a"), None, "$5", 600, 1);
        assert!(state.reminders_told(600).unwrap().notify);
        state.reminders.set(&key("old/!q"), None, "$6", 700, 1);
        assert!(!state.reminders_told(700).unwrap().notify);
        // Several at once: told too, leading to the first one listed.
        state.reminders.set(&key("old/!q"), None, "$8", 750, 1);
        state.reminders.set(&key("!a"), None, "$9", 760, 1);
        assert_eq!(
            state.reminders_told(760),
            Some(Told {
                line: "2 reminders are due.".into(),
                room: Some(key("!a")),
                notify: true,
            })
        );
        state.reminders.dismiss(&key("old/!q"), "$8");
        state.reminders.dismiss(&key("!a"), "$9");
        state.prefs.notifications = false;
        state.reminders.set(&key("!a"), None, "$7", 800, 1);
        assert!(!state.reminders_told(800).unwrap().notify);
        state.reminders.dismiss(&key("!a"), "$5");
        state.reminders.dismiss(&key("old/!q"), "$6");
        state.reminders.dismiss(&key("!a"), "$7");
        assert_eq!(state.reminders_due(900), 4);
        // Telling changes nothing that is kept.
        assert!(!state.reminders_dirty);

        // Before the first rooms are listed nothing is told, and it is
        // not taken for told.
        let mut early = ClientState::new(vec![account("default", "home")]);
        early.reminders.set(&key("!z"), None, "$1", 200, 1);
        assert_eq!(early.reminders_told(300), None);
        early.rooms = vec![room("!z", "Lunch", 0)];
        assert_eq!(
            early.reminders_told(300).map(|told| told.line),
            Some("Reminder: a message in Lunch.".to_owned())
        );

        // With several accounts, not before each has listed its rooms:
        // the second's room would be "not listed" and taken for told.
        let mut two = ClientState::new(vec![account("default", "home"), account("work", "Work")]);
        two.focused = false;
        two.reminders.set(&key("work/!z"), None, "$1", 200, 1);
        two.rooms = vec![room("!z", "Lunch", 0)];
        assert_eq!(two.reminders_told(300), None);
        assert_eq!(two.reminder_alarms(100), None);
        two.rooms.push(room("work/!z", "Lunch", 1));
        assert!(two.reminder_alarms(100).is_some());
        assert_eq!(
            two.reminders_told(300),
            Some(Told {
                line: "Reminder: a message in Lunch.".into(),
                room: Some(key("work/!z")),
                notify: true,
            })
        );
        // One that lists none (no rooms, or not syncing) holds them back
        // only for a while after the start.
        let mut stuck = ClientState::new(vec![account("default", "home"), account("work", "Work")]);
        stuck.reminders.set(&key("!z"), None, "$1", 200, 1);
        stuck.rooms = vec![room("!z", "Lunch", 0)];
        assert_eq!(stuck.reminders_told(300), None);
        stuck.started -= NOTIFICATION_WARMUP;
        assert!(stuck.reminders_told(300).is_some());
    }

    #[test]
    fn a_room_left_and_an_account_signed_out_take_theirs_one_not_running_keeps_them() {
        let mut state = state();
        state.reminders.set(&key("!z"), None, "$1", 500, 1);
        state.reminders.set(&key("!z"), Some("$root"), "$2", 500, 1);
        state.reminders.set(&key("!a"), None, "$3", 500, 1);
        state.reminders.set(&key("work/!z"), None, "$1", 500, 1);
        state.reminders.set(&key("workshop/!c"), None, "$5", 500, 1);
        // Left: the room's, its thread's too; not the other account's
        // room of the same id.
        state.leave(&key("!z"));
        assert!(std::mem::take(&mut state.reminders_dirty));
        let rooms = |state: &ClientState| -> Vec<String> {
            state
                .reminders
                .iter()
                .map(|reminder| reminder.room.to_string())
                .collect()
        };
        assert_eq!(rooms(&state), ["!a", "work/!z", "workshop/!c"]);
        state.leave(&key("!z"));
        assert!(!state.reminders_dirty);
        // An account that only goes from the list (not running any
        // more) keeps its reminders: they cannot be opened, and wait.
        state.forget_account(1);
        assert_eq!(rooms(&state), ["!a", "work/!z", "workshop/!c"]);
        assert_eq!(state.reminder_gone(&key("work/!z")), Some(NOT_SIGNED_IN));
        // Signed out: its profile's go, and only its.
        assert!(state.forget_profile("work"));
        assert!(std::mem::take(&mut state.reminders_dirty));
        assert_eq!(rooms(&state), ["!a", "workshop/!c"]);
        assert!(state.forget_profile("default"));
        assert_eq!(rooms(&state), ["workshop/!c"]);
        assert!(!state.forget_profile("default"));
    }
}
