// SPDX-License-Identifier: MPL-2.0

//! `Accounts` (mothrix-core) serving the terminal UI's `App`, against
//! stand-in backends.

use std::time::Duration;

use tokio::sync::mpsc;

use crate::{
    accounts::*,
    app::App,
    matrix::{self, Command, Update},
    model::{Conversation, Item, OpenPoll, RoomEntry, SearchHit, VerifyState},
    room_key::RoomKey,
    theme,
    verify::VerifyInput,
};

/// The other ends of a stand-in backend: what it was sent, and a way to
/// send updates as if from the server.
struct Fake {
    commands: mpsc::UnboundedReceiver<Command<String>>,
    updates: mpsc::UnboundedSender<Update<String>>,
}

impl Fake {
    fn sent(&mut self) -> Vec<String> {
        let mut sent = Vec::new();
        while let Ok(command) = self.commands.try_recv() {
            sent.push(format!("{command:?}"));
        }
        sent
    }
}

fn fake(user_id: &str) -> (matrix::Backend, Fake) {
    let (update_tx, updates) = mpsc::unbounded_channel();
    let (commands, command_rx) = mpsc::unbounded_channel();
    let backend = matrix::Backend {
        updates,
        commands,
        user_id: user_id.to_owned(),
    };
    (
        backend,
        Fake {
            commands: command_rx,
            updates: update_tx,
        },
    )
}

/// Accounts "default" and "work", each behind a stand-in.
fn two_accounts() -> (Accounts, App, Fake, Fake) {
    let (mut accounts, _) = spawn(Vec::new());
    let (home, home_fake) = fake("@me:home");
    let (work, work_fake) = fake("@me:work");
    let mut app = App::new(theme::THEMES[0], String::new());
    app.state.accounts = vec![
        accounts.add_backend("default".into(), home, None),
        accounts.add_backend("work".into(), work, None),
    ];
    (accounts, app, home_fake, work_fake)
}

/// Hand everything the stand-ins sent on to the app.
async fn pump(accounts: &mut Accounts, app: &mut App) {
    while let Ok(Some((id, update))) =
        tokio::time::timeout(Duration::from_millis(50), accounts.updates.recv()).await
    {
        accounts.deliver(app, id, update);
    }
}

/// A room as a backend lists it (by its id), or as the app holds it.
fn room<R: for<'a> From<&'a str> + Default>(id: &str, name: &str) -> RoomEntry<R> {
    RoomEntry {
        id: id.into(),
        name: name.into(),
        ..RoomEntry::default()
    }
}

#[tokio::test]
async fn rooms_of_each_account_arrive_under_their_keys() {
    let (mut accounts, mut app, home, work) = two_accounts();
    home.updates
        .send(Update::Rooms(vec![room("!a", "Lunch")]))
        .unwrap();
    work.updates
        .send(Update::Rooms(vec![room("!a", "Standup")]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    let rooms: Vec<_> = app
        .state
        .rooms
        .iter()
        .map(|room| (room.id.as_str(), room.account))
        .collect();
    assert_eq!(rooms, [("!a", 0), ("work/!a", 1)]);

    // And so does whatever else names a room.
    app.state.open_room = Some("work/!a".into());
    work.updates
        .send(Update::Timeline {
            room: "!a".into(),
            items: vec![Item::default()],
        })
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.state.items.len(), 1);
}

#[tokio::test]
async fn paused_once_every_account_stopped_syncing_and_resumed_only_after() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    assert!(!accounts.paused());
    // Not paused: coming to the front starts nothing.
    accounts.resume();
    assert!(home.sent().is_empty());

    accounts.pause();
    assert_eq!(home.sent(), ["Pause(1)"]);
    assert_eq!(work.sent(), ["Pause(1)"]);
    home.updates.send(Update::Paused(1)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(!accounts.paused(), "work still syncs");
    work.updates.send(Update::Paused(1)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(accounts.paused());

    accounts.resume();
    assert!(!accounts.paused());
    assert_eq!(home.sent(), ["Resume"]);
    assert_eq!(work.sent(), ["Resume"]);
    // A late word of an earlier pause makes no new one.
    home.updates.send(Update::Paused(1)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(!accounts.paused());

    // An account signed out while pausing is not waited for.
    accounts.pause();
    home.updates.send(Update::Paused(2)).unwrap();
    pump(&mut accounts, &mut app).await;
    accounts.sign_out(&mut app, 1);
    assert!(accounts.paused());
}

#[tokio::test]
async fn a_pause_while_paused_waits_for_the_stores_to_close_again() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    accounts.pause();
    home.updates.send(Update::Paused(1)).unwrap();
    work.updates.send(Update::Paused(1)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(accounts.paused());
    assert!(accounts.pausing());
    home.sent();
    work.sent();

    // A notification's answer opened a store meanwhile: the app pauses
    // again, and that pause waits for every account's word anew.
    accounts.pause();
    assert_eq!(home.sent(), ["Pause(2)"]);
    assert!(!accounts.paused());
    home.updates.send(Update::Paused(2)).unwrap();
    work.updates.send(Update::Paused(2)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(accounts.paused());

    accounts.resume();
    assert!(!accounts.pausing());
}

#[tokio::test]
async fn the_late_answer_to_an_earlier_pause_does_not_count_for_the_next() {
    let (mut accounts, mut app, home, work) = two_accounts();
    // Away, back and away again before the first pause was done.
    accounts.pause();
    accounts.resume();
    accounts.pause();
    home.updates.send(Update::Paused(1)).unwrap();
    work.updates.send(Update::Paused(1)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(!accounts.paused(), "the stores open again before pause 2");
    home.updates.send(Update::Paused(2)).unwrap();
    work.updates.send(Update::Paused(2)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(accounts.paused());
}

#[tokio::test]
async fn commands_go_to_the_account_of_their_room() {
    let (mut accounts, app, mut home, mut work) = two_accounts();
    accounts.send(&app, Command::Open("!a".into()));
    assert_eq!(home.sent(), [r#"Open("!a")"#]);
    // Opening a room of the other account lets go of the first one.
    accounts.send(&app, Command::Open("work/!a".into()));
    assert_eq!(home.sent(), ["Close"]);
    assert_eq!(work.sent(), [r#"Open("!a")"#]);
    accounts.send(
        &app,
        Command::SetFavourite {
            room: "work/!b".into(),
            value: true,
        },
    );
    assert_eq!(work.sent(), [r#"SetFavourite { room: "!b", value: true }"#]);
    assert!(home.sent().is_empty());
}

/// The same words looked for again, now with one account shown: the
/// other account's answer to the first search comes late, and is not
/// one of this search's (issue 3 on GitHub).
#[tokio::test]
async fn a_search_repeated_for_one_account_takes_no_late_answer_of_another() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    let everywhere = || Command::Search {
        nth: 0,
        query: "lunch".into(),
        room: None,
    };
    accounts.send(&app, everywhere());
    assert_eq!(
        work.sent(),
        [r#"Search { nth: 1, query: "lunch", room: None }"#]
    );
    home.sent();
    // Only home is shown: the same search goes to it alone.
    app.state.account_filter = Some(0);
    accounts.send(&app, everywhere());
    assert_eq!(
        home.sent(),
        [r#"Search { nth: 2, query: "lunch", room: None }"#]
    );
    assert!(work.sent().is_empty());
    let answer = |nth, room: &str, ts_ms| Update::SearchResults {
        nth,
        query: "lunch".into(),
        room: None,
        hits: vec![SearchHit {
            room: room.into(),
            room_name: "Room".into(),
            ts_ms,
            ..SearchHit::default()
        }],
    };
    // Home's answer to the first search too: an older one of its own.
    home.updates.send(answer(1, "!old", 9)).unwrap();
    home.updates.send(answer(2, "!a", 1)).unwrap();
    work.updates.send(answer(1, "!b", 2)).unwrap();
    app.overlays.open(crate::app::Search {
        searched: Some(("lunch".into(), true)),
        ..crate::app::Search::default()
    });
    pump(&mut accounts, &mut app).await;
    let rooms: Vec<_> = app
        .overlays
        .get::<crate::app::Search>()
        .map(|search| search.hits.iter().map(|hit| hit.room.clone()).collect())
        .unwrap_or_default();
    assert_eq!(rooms, [RoomKey::from("!a")]);
}

/// The open polls of both accounts in one list, newest first, each
/// with its account's label and its room's key; said to be waited for
/// until both answered; and a late answer to an earlier asking dropped.
#[tokio::test]
async fn the_open_polls_of_the_accounts_are_merged_and_a_late_answer_is_dropped() {
    use crate::app::PollsDialog;
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    let poll = |room: &str, event_id: &str, ts_ms| OpenPoll {
        room: room.to_owned(),
        room_name: "Lunch".into(),
        event_id: event_id.into(),
        ts_ms,
        question: "Where?".into(),
        ..OpenPoll::default()
    };
    let answer = |nth, polls| Update::OpenPolls { nth, polls };
    let listed = |app: &App| -> (Vec<(String, String, String)>, bool) {
        let dialog = app.overlays.get::<PollsDialog>().expect("the dialog");
        let polls = dialog
            .polls
            .iter()
            .map(|poll| {
                (
                    poll.room.to_string(),
                    poll.event_id.clone(),
                    poll.account.clone(),
                )
            })
            .collect();
        (polls, dialog.waiting)
    };
    let row = |room: &str, event_id: &str, account: &str| {
        (room.to_owned(), event_id.to_owned(), account.to_owned())
    };

    // Asked once: both accounts, with the asking's number.
    app.overlays.open(PollsDialog {
        waiting: true,
        ..PollsDialog::default()
    });
    accounts.send(&app, Command::OpenPolls { nth: 0 });
    assert_eq!(home.sent(), ["OpenPolls { nth: 1 }"]);
    assert_eq!(work.sent(), ["OpenPolls { nth: 1 }"]);
    // Asked again: what the first asking still brings is not this one's.
    accounts.send(&app, Command::OpenPolls { nth: 0 });
    assert_eq!(home.sent(), ["OpenPolls { nth: 2 }"]);
    assert_eq!(work.sent(), ["OpenPolls { nth: 2 }"]);
    work.updates
        .send(answer(1, vec![poll("!voted", "$since", 99)]))
        .unwrap();
    home.updates
        .send(answer(
            2,
            vec![poll("!a", "$new", 9), poll("!a", "$old", 3)],
        ))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    // Home's alone, and the other account is still waited for.
    assert_eq!(
        listed(&app),
        (
            vec![row("!a", "$new", "default"), row("!a", "$old", "default")],
            true
        )
    );
    work.updates
        .send(answer(2, vec![poll("!b", "$mid", 5)]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(
        listed(&app),
        (
            vec![
                row("!a", "$new", "default"),
                row("work/!b", "$mid", "work"),
                row("!a", "$old", "default"),
            ],
            false
        )
    );

    // With one account shown, only it is asked, and nothing is waited
    // for of the other; what that one found before is gone.
    app.state.account_filter = Some(1);
    accounts.send(&app, Command::OpenPolls { nth: 0 });
    assert!(home.sent().is_empty());
    assert_eq!(work.sent(), ["OpenPolls { nth: 3 }"]);
    work.updates.send(answer(3, Vec::new())).unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(listed(&app), (Vec::new(), false));
}

#[tokio::test]
async fn a_search_everywhere_merges_the_accounts_newest_first() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    accounts.send(
        &app,
        Command::Search {
            nth: 0,
            query: "lunch".into(),
            room: None,
        },
    );
    assert_eq!(home.sent().len(), 1);
    assert_eq!(work.sent().len(), 1);
    let hit = |room: &str, ts_ms| SearchHit {
        room: room.into(),
        room_name: "Room".into(),
        ts_ms,
        ..SearchHit::default()
    };
    home.updates
        .send(Update::SearchResults {
            nth: 1,
            query: "lunch".into(),
            room: None,
            hits: vec![hit("!a", 1)],
        })
        .unwrap();
    work.updates
        .send(Update::SearchResults {
            nth: 1,
            query: "lunch".into(),
            room: None,
            hits: vec![hit("!b", 2)],
        })
        .unwrap();
    // An answer to an older search is left out.
    work.updates
        .send(Update::SearchResults {
            nth: 0,
            query: "old".into(),
            room: None,
            hits: vec![hit("!c", 3)],
        })
        .unwrap();
    // And one room's answer for the same words (searched there before),
    // which came late: it is not one for all chats.
    home.updates
        .send(Update::SearchResults {
            nth: 0,
            query: "lunch".into(),
            room: Some("!a".into()),
            hits: vec![hit("!d", 4)],
        })
        .unwrap();
    app.overlays.open(crate::app::Search {
        searched: Some(("lunch".into(), true)),
        ..crate::app::Search::default()
    });
    pump(&mut accounts, &mut app).await;
    let hits: Vec<_> = app
        .overlays
        .get::<crate::app::Search>()
        .map(|search| {
            search
                .hits
                .iter()
                .map(|hit| (hit.room.clone(), hit.room_name.clone()))
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        hits,
        [
            (RoomKey::from("work/!b"), "work › Room".to_owned()),
            (RoomKey::from("!a"), "default › Room".to_owned()),
        ]
    );
}

#[tokio::test]
async fn news_of_an_account_not_shown_says_whose_it_is() {
    let (mut accounts, mut app, _home, work) = two_accounts();
    work.updates
        .send(Update::Notice("Signed in.".into()))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.notice.as_deref(), Some("[work] Signed in."));
}

#[test]
fn room_keys_carry_the_profile_except_for_the_default_one() {
    let prefixes: Vec<String> = ["default", "work", "school"]
        .iter()
        .map(|profile| prefix_for(profile))
        .collect();
    assert_eq!(prefixes, ["", "work/", "school/"]);
    assert_eq!(
        split(&prefixes, &RoomKey::from("!a:x.org")),
        Some((0, "!a:x.org"))
    );
    assert_eq!(
        split(&prefixes, &RoomKey::from("work/!a:x.org")),
        Some((1, "!a:x.org"))
    );
    assert_eq!(
        split(&prefixes, &RoomKey::from("school/!b:y.org")),
        Some((2, "!b:y.org"))
    );
    // A profile that is not running, and what is no room's key.
    assert_eq!(split(&prefixes, &RoomKey::from("gone/!a:x.org")), None);
    assert_eq!(split(&prefixes, &RoomKey::from("")), None);
}

#[test]
fn a_key_of_an_account_that_is_not_running_is_nobody_else_s() {
    let prefixes = vec![prefix_for("work")];
    assert_eq!(
        split(&prefixes, &RoomKey::from("work/!a:x.org")),
        Some((0, "!a:x.org"))
    );
    // The default account's room (it did not start, or was signed out):
    // not the only running account's, though that may be in the room too.
    assert_eq!(split(&prefixes, &RoomKey::from("!a:x.org")), None);
}

#[tokio::test]
async fn a_command_for_a_room_of_an_account_that_is_gone_goes_to_no_other() {
    // "default" and "work" are both in !r; a notification of "default"
    // is still there when "default" is signed out.
    let (mut accounts, mut app, _home, mut work) = two_accounts();
    accounts.remove(&mut app, 0);
    assert!(accounts.client_of(&RoomKey::from("!r")).is_none());
    accounts.send(
        &app,
        Command::Send {
            into: Conversation::new(RoomKey::from("!r"), None),
            text: "on my way".into(),
            emote: false,
            mentions: Vec::new(),
        },
    );
    accounts.send(&app, Command::MarkRead { room: "!r".into() });
    assert!(work.sent().is_empty());
    // Its own rooms still reach it.
    accounts.send(
        &app,
        Command::MarkRead {
            room: "work/!r".into(),
        },
    );
    assert_eq!(work.sent(), [r#"MarkRead { room: "!r" }"#]);
    // And the user is told.
    pump(&mut accounts, &mut app).await;
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|said| said.contains("not signed in"))
    );
}

#[tokio::test]
async fn a_signed_out_account_s_rooms_and_folds_do_not_wait_for_the_next_of_its_name() {
    let (mut accounts, mut app, _home, mut work) = two_accounts();
    fn section<R: for<'a> From<&'a str>>(name: &str, rooms: &[&str]) -> crate::model::Section<R> {
        crate::model::Section {
            name: name.into(),
            rooms: rooms.iter().map(|room| (*room).into()).collect(),
        }
    }
    work.updates
        .send(Update::Sections(
            crate::sections::Said::Sections(vec![section("Clients", &["!c"])]).into(),
        ))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    app.state
        .sections
        .assign(&RoomKey::from("!a"), Some("Clients"))
        .unwrap();
    app.state.folded =
        crate::sidebar::Folds::new(["work:Clients", "@work", "Clients"].map(str::to_owned));
    accounts.sync_sections(&mut app);
    work.sent();
    app.state.config_dirty = false;
    app.state
        .drafts
        .keep(&RoomKey::from("work/!c"), Some("$t"), "work's");
    app.state.drafts.keep(&RoomKey::from("!a"), None, "mine");

    assert_eq!(accounts.sign_out(&mut app, 1).as_deref(), Some("work"));
    assert_eq!(app.state.sections[..], [section("Clients", &["!a"])]);
    assert_eq!(app.state.folded.keys(), ["Clients"]);
    assert!(app.state.config_dirty);
    // Its drafts go too, and only its.
    assert_eq!(
        app.state.drafts.get(&RoomKey::from("work/!c"), Some("$t")),
        None
    );
    assert_eq!(
        app.state.drafts.get(&RoomKey::from("!a"), None),
        Some("mine")
    );
    assert!(app.state.drafts_dirty);

    // Another account signs in as "work". What the config file still
    // held for that name (a sign-out by `mothrix logout`) is not its.
    app.state.sections =
        crate::sections::OwnSections::new(vec![section("Clients", &["!a", "work/!old"])]);
    let (other, mut other_fake) = fake("@someone:else");
    app.state
        .accounts
        .push(accounts.add_backend("work".into(), other, None));
    accounts.newly_signed_in();
    other_fake
        .updates
        .send(Update::Sections(crate::sections::Said::Nothing.into()))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    accounts.sync_sections(&mut app);
    assert_eq!(app.state.sections[..], [section("Clients", &["!a"])]);
    assert!(
        other_fake.sent().is_empty(),
        "nothing of the old account goes up"
    );
}

#[tokio::test]
async fn a_backend_that_ended_takes_its_verification_along() {
    let (mut accounts, mut app, home, work) = two_accounts();
    work.updates
        .send(Update::Verify(Some(VerifyState::Waiting)))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(app.overlays.is_open::<VerifyState>());
    // Work's backend stops (its sync could not go on).
    drop(work);
    pump(&mut accounts, &mut app).await;
    assert!(!app.overlays.is_open::<VerifyState>());
    // The other account can verify now, instead of being turned down.
    home.updates
        .send(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(matches!(
        app.overlays.get::<VerifyState>(),
        Some(VerifyState::Incoming { .. })
    ));
}

#[tokio::test]
async fn a_verification_stays_with_its_account() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    work.updates
        .send(Update::Verify(Some(VerifyState::Incoming {
            device: "Phone".into(),
        })))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(app.overlays.is_open::<VerifyState>());
    // The answer goes back to the account that asked.
    accounts.send(&app, Command::Verify(VerifyInput::Accept));
    assert_eq!(work.sent(), ["Verify(Accept)"]);
    assert!(home.sent().is_empty());
    // News that it ended from the other account changes nothing.
    home.updates.send(Update::Verify(None)).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(app.overlays.is_open::<VerifyState>());
    // Signing that account out ends it.
    accounts.remove(&mut app, 1);
    assert!(!app.overlays.is_open::<VerifyState>());
}

#[tokio::test]
async fn sections_come_from_each_account_and_changes_here_go_back_to_it() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    app.state.sections = crate::sections::OwnSections::new(vec![crate::model::Section {
        name: "Mine".into(),
        rooms: vec!["!old".into()],
    }]);
    // Nothing goes out before an account said what it stores.
    accounts.sync_sections(&mut app);
    assert!(home.sent().is_empty());

    // Home stores nothing yet: this device's sections go up to it.
    home.updates
        .send(Update::Sections(crate::sections::Said::Nothing.into()))
        .unwrap();
    // Work stores a section of its own: it is merged in, under keys.
    work.updates
        .send(Update::Sections(
            crate::sections::Said::Sections(vec![crate::model::Section {
                name: "Clients".into(),
                rooms: vec!["!c".into()],
            }])
            .into(),
        ))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.state.sections.len(), 2);
    assert_eq!(app.state.sections[1].name, "Clients");
    assert_eq!(app.state.sections[1].rooms, ["work/!c"]);
    accounts.sync_sections(&mut app);
    let sent = home.sent();
    assert!(
        sent.len() == 1 && sent[0].starts_with("SetSections") && sent[0].contains("!old"),
        "{sent:?}"
    );
    assert!(work.sent().is_empty());

    // A room of work moved here into "Mine": only work hears of it, as ids.
    // (An emptied section goes.)
    app.state
        .sections
        .assign(&RoomKey::from("work/!c"), Some("Mine"))
        .unwrap();
    assert_eq!(app.state.sections.len(), 1);
    accounts.sync_sections(&mut app);
    let sent = work.sent();
    assert!(
        sent.len() == 1 && sent[0].contains("Mine") && sent[0].contains("\"!c\""),
        "{sent:?}"
    );
    assert!(!sent[0].contains("work/"), "{sent:?}");
    assert!(home.sent().is_empty());
}

#[tokio::test]
async fn a_message_is_read_where_it_is_shown_and_sent_by_the_target_s_account() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    accounts.send(&app, Command::Open("work/!a".into()));
    work.sent();
    // Into a room of the other account: the open room's account reads it…
    accounts.send(
        &app,
        Command::Forward {
            event_id: "$1".into(),
            to: "!b".into(),
        },
    );
    assert!(home.sent().is_empty());
    let sent = work.sent();
    assert!(
        sent.len() == 1 && sent[0].contains("Forward") && sent[0].contains(r#"to: RoomKey("!b")"#),
        "{sent:?}"
    );
    work.updates
        .send(Update::ToForward {
            to: "!b".into(),
            content: r#"{"msgtype":"m.text","body":"hi"}"#.into(),
            encrypted_file: false,
        })
        .unwrap();
    pump(&mut accounts, &mut app).await;
    // …and the target's account sends it, into its room by its id.
    let sent = home.sent();
    assert!(
        sent.len() == 1
            && sent[0].starts_with("SendForwarded")
            && sent[0].contains(r#"room: "!b""#),
        "{sent:?}"
    );
    assert!(work.sent().is_empty());

    // Within one account the same way round.
    accounts.send(
        &app,
        Command::Forward {
            event_id: "$1".into(),
            to: "work/!c".into(),
        },
    );
    assert!(work.sent()[0].contains(r#"to: RoomKey("work/!c")"#));
    work.updates
        .send(Update::ToForward {
            to: "work/!c".into(),
            content: "{}".into(),
            encrypted_file: true,
        })
        .unwrap();
    pump(&mut accounts, &mut app).await;
    let sent = work.sent();
    assert!(
        sent.len() == 1
            && sent[0].contains(r#"room: "!c""#)
            && sent[0].contains("encrypted_file: true"),
        "{sent:?}"
    );
}

#[tokio::test]
async fn swapped_accounts_take_their_rooms_commands_and_sections_along() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    home.updates
        .send(Update::Rooms(vec![room("!a", "Lunch")]))
        .unwrap();
    work.updates
        .send(Update::Rooms(vec![room("!b", "Standup")]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    accounts.swap(&mut app, 0, 1);
    assert_eq!(app.state.accounts[0].profile, "work");

    // A new room list of home comes after work's, under home's keys.
    home.updates
        .send(Update::Rooms(vec![room("!a", "Lunch"), room("!c", "Gym")]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    let rooms: Vec<_> = app
        .state
        .rooms
        .iter()
        .map(|room| (room.id.as_str(), room.account))
        .collect();
    assert_eq!(rooms, [("work/!b", 0), ("!a", 1), ("!c", 1)]);

    accounts.send(&app, Command::Open("!c".into()));
    assert_eq!(home.sent(), [r#"Open("!c")"#]);
    assert!(work.sent().is_empty());

    // Home's share of the sections still goes to home.
    home.updates
        .send(Update::Sections(crate::sections::Said::Nothing.into()))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    app.state
        .sections
        .assign(&RoomKey::from("!a"), Some("Mine"))
        .unwrap();
    accounts.sync_sections(&mut app);
    let sent = home.sent();
    assert!(sent.len() == 1 && sent[0].contains("Mine"), "{sent:?}");
    assert!(work.sent().is_empty());
}

#[tokio::test]
async fn one_verification_at_a_time_and_the_other_account_s_is_turned_down() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    let asks = |device: &str| {
        Update::Verify(Some(VerifyState::Incoming {
            device: device.into(),
        }))
    };
    home.updates.send(asks("Phone")).unwrap();
    pump(&mut accounts, &mut app).await;
    work.updates.send(asks("Laptop")).unwrap();
    pump(&mut accounts, &mut app).await;
    // The dialog is still the first one's, and the second was told no.
    assert!(matches!(
        app.overlays.get::<VerifyState>(),
        Some(VerifyState::Incoming { device }) if device == "Phone"
    ));
    assert!(work.sent().iter().any(|sent| sent.contains("Cancel")));
    assert!(home.sent().is_empty());
    // Work's end of it (the answer to being turned down) is not said
    // again, and asks for no second cancel.
    app.notice = None;
    work.updates
        .send(Update::Verify(Some(VerifyState::Failed(
            "Cancelled".into(),
        ))))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.notice, None);
    assert!(work.sent().is_empty());
    // Once the first is done, the other account can verify.
    home.updates
        .send(Update::Verify(Some(VerifyState::Done)))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    work.updates.send(asks("Laptop")).unwrap();
    pump(&mut accounts, &mut app).await;
    assert!(matches!(
        app.overlays.get::<VerifyState>(),
        Some(VerifyState::Incoming { device }) if device == "Laptop"
    ));
}

#[tokio::test]
async fn a_link_s_preview_is_asked_of_its_room_s_account() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    home.updates
        .send(Update::Rooms(vec![room("!a", "Lunch")]))
        .unwrap();
    work.updates
        .send(Update::Rooms(vec![room("!w", "Standup")]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    app.state.prefs.link_previews = true;
    app.state.open_room = Some("!a".into());
    // The other account is shown alone; a message with a link arrives
    // in the open room.
    app.state.account_filter = Some(1);
    home.updates
        .send(Update::Timeline {
            room: "!a".into(),
            items: vec![Item {
                event_id: "$1".into(),
                body: "see https://example.org/a".into(),
                ..Item::default()
            }],
        })
        .unwrap();
    pump(&mut accounts, &mut app).await;
    for command in app.take_commands() {
        accounts.send(&app, command);
    }
    assert!(work.sent().is_empty());
    let asked = home.sent();
    assert!(
        asked
            .iter()
            .any(|command| command
                == r#"PreviewLink { room: "!a", url: "https://example.org/a" }"#),
        "{asked:?}"
    );
}

#[tokio::test]
async fn a_command_for_an_account_goes_to_that_one_or_to_none() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    home.updates
        .send(Update::Rooms(vec![room("!a", "Lunch")]))
        .unwrap();
    pump(&mut accounts, &mut app).await;
    // The open room is home's; the dialog was about work.
    app.state.open_room = Some("!a".into());
    let to = |account, user_id: &str| Command::To {
        account,
        command: Box::new(Command::StartDm {
            user_id: user_id.into(),
        }),
    };
    accounts.send(&app, to(1, "@amy:x"));
    assert_eq!(work.sent(), [r#"StartDm { user_id: "@amy:x" }"#]);
    assert!(home.sent().is_empty());
    // Without one: the open room's account.
    accounts.send(
        &app,
        Command::StartDm {
            user_id: "@ben:x".into(),
        },
    );
    assert_eq!(home.sent(), [r#"StartDm { user_id: "@ben:x" }"#]);
    // One that is gone: to nobody, and the user hears why.
    accounts.send(&app, to(5, "@cleo:x"));
    assert!(home.sent().is_empty() && work.sent().is_empty());
    pump(&mut accounts, &mut app).await;
    assert!(
        app.notice
            .as_deref()
            .is_some_and(|notice| notice.contains("no longer signed in")),
        "{:?}",
        app.notice
    );
}

#[tokio::test]
async fn sections_that_cannot_be_read_are_said_once_and_what_is_written_names_its_room() {
    let (mut accounts, mut app, mut home, mut work) = two_accounts();
    // Work's sections are in a form this mothrix does not read: from
    // here on nothing of them is kept in step, and the user hears why.
    let unreadable = || Update::Sections(crate::sections::Said::Unreadable.into());
    work.updates.send(unreadable()).unwrap();
    pump(&mut accounts, &mut app).await;
    let notice = app.notice.take().unwrap_or_default();
    assert!(
        notice.contains("cannot be read") && notice.contains("work"),
        "{notice}"
    );
    // Once: the store is looked at every few seconds.
    work.updates.send(unreadable()).unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.notice, None);
    app.state
        .sections
        .assign(&RoomKey::from("work/!b"), Some("Team"))
        .unwrap();
    accounts.sync_sections(&mut app);
    assert!(work.sent().is_empty());

    // A file for a room of the work account goes to that account, under
    // the room's id, with the thread it was written in.
    accounts.send(
        &app,
        Command::SendFile {
            into: Conversation::new(RoomKey::from("work/!b"), Some("$root".into())),
            path: "/tmp/a.png".into(),
            caption: None,
        },
    );
    assert!(home.sent().is_empty());
    let sent = work.sent();
    assert!(
        sent.len() == 1 && sent[0].contains(r#"room: "!b""#) && sent[0].contains("$root"),
        "{sent:?}"
    );
    // And a refused message comes back under the room's key.
    work.updates
        .send(Update::NotSent {
            into: Conversation::new("!b".to_owned(), None),
            text: "hello".into(),
            mentions: Vec::new(),
            why: mothrix_core::matrix::NO_LONGER_OPEN.into(),
        })
        .unwrap();
    pump(&mut accounts, &mut app).await;
    assert_eq!(app.state.drafts.get(&RoomKey::from("work/!b"), None), None);
    assert_eq!(app.composer.text(), "hello");
}
