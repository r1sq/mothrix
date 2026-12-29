# Working on mothrix

mothrix is a terminal Matrix client (Rust, ratatui, matrix-sdk 0.21).
What it does for a user is in
[README.md](README.md); this file is what you need to change it.

## Commands

```sh
cargo build                 # target/debug/mothrix
cargo test                  # unit tests, including screen rendering and clicks
just test                   # the tests of all crates, and the nsh screens' (nsh test ui)
just lint                   # cargo fmt --check, clippy (all crates) with warnings as errors, nsh check of the screens
just audit                  # the crates in Cargo.lock against known advisories (asks osv.dev)
cargo build --release       # what the user runs: target/release/mothrix
just deb                    # target/mothrix_<version>_<arch>.deb
just site                   # the website in target/site (see "The website" below)
```

Before a commit: `cargo fmt`, `cargo clippy --workspace --all-targets`
without warnings, `cargo test --workspace` green. When a change is
user-visible, update the docs (`docs/features.md`, and `docs/usage.md` or
`docs/configuration.md` for keys, commands and settings; README.md only
for what belongs among its highlights), the help text in
`crates/mothrix-tui/src/main.rs` (`HELP`) and, for commands and options,
`docs/mothrix.1`.

`cargo` is in `~/.cargo/bin`; a shell that says "cargo: command not found"
needs that on its `PATH`. A piped command hides that error, so check it
once.

Disk space on the development machine is tight: a second cargo target
directory (cross builds, musl, LTO) takes over 1 GB. Check `df -h / /tmp`
first and delete such folders afterwards.

## Layout

A Cargo workspace of three crates. `mothrix-core` is everything that is not
the terminal: the Matrix backend, several accounts at once, the plain data the
UI shows, and what reads messages for showing them. Nothing in it draws
or reads keys (except the password prompt of `mothrix login`).
`mothrix-tui` is the terminal client; its binary is `mothrix`. `mothrix-ffi`
is mothrix-core for the iOS app (UniFFI; see [docs/ios.md](docs/ios.md)):
its `view.rs` keeps what the app shows and turns the app's actions into
commands, so that the SwiftUI side only draws. `mothrix-gui` is the desktop GUI's
engine (`mothrix-engine`): mothrix-ffi's view over stdin and stdout, for
the nsh screens in `desktop/` (see [docs/desktop.md](docs/desktop.md)).

The backend sends plain data ([`Update`]) and receives [`Command`]s over
channels. A front end never sees an `Update`: `Accounts::deliver` keeps
what is the accounts' own, `ClientState::take` what is the client
state's, and the rest reaches the front end as a `ForFrontEnd`
(`FrontEnd::on_update`). All state and input handling of the TUI is free of matrix-sdk,
so that it can be tested without a server. Its root re-exports the core's
modules (`use mothrix_core::{matrix, model, …}` in `main.rs`), so inside
the TUI they are `crate::matrix` and so on, like its own.

`crates/mothrix-core/src/`:

| File | What is in it |
|------|---------------|
| `accounts.rs` | several accounts at once: merges their updates, routes commands; restoring, signing in (`SignIn::from_form`, `start_sign_in`) and signing out; `deliver` routes each `Update`: the accounts' own (sections, a message to forward, sync status, own name, verified, paused) stays here, the rest goes through `FrontEnd::tell` (`ClientState::take`) to `FrontEnd::on_update`; `FrontEnd` is what it needs of a front end (not `pref_rows::FrontEnd`, which names one) (its `ClientState`, `on_update` with a `ForFrontEnd`, two small hooks) |
| `client_state.rs` | `ClientState`: what both front ends know about the accounts and rooms (each holds one as `state`), and what is decided on it alike: when to notify, which account a command goes to, swapping and signing out accounts, opening rooms and threads (`Opening`), closing, leaving a room (`leave`, `Left`: its drafts go), a search hit opened and looked for only where its room opened (`open_hit`), what of an account goes when it is signed out (`forget_profile`: sections, fold state, drafts), the drafts (`drafts`, `drafts_dirty`), what an update changes of the rooms and the conversation shown, and what is left of it for a front end (`take`, `ForFrontEnd`: every variant a front end matches; the accounts' own updates have none), goto, what the config file keeps (`shown`, `config_dirty`), who an @-word in the open room is for (`mention_matches`), where a message can be forwarded (`forward_targets`) |
| `matrix.rs` | the backend of one account: sync, timelines, every `Command` |
| `matrix/account.rs` | an account's files and getting a client for them: a profile's folder (`Paths`), the session file, the lock that keeps a second process out (`hold`) or the stores shared (`share_stores`), `restore`, `sign_in` (and `login`, the terminal's prompts), `sign_out` and `logout`, deleting the files (`forget`); the client it gives is what `matrix::spawn` runs |
| `matrix/media.rs` | attachments on this computer: downloaded and saved under a safe name (`open_media`), then opened by the desktop, played with mpv (`stop_audio`), handed to the app (`hand_media_over`) or only kept, by what they are; `open_with_desktop` for files and addresses |
| `matrix/events.rs` | `mothrix events`: a room's newest events as their shapes (`shape_of`: keys and the fields that say the format; of a message's words only how they are built), to share what a server sends without what was said |
| `convert.rs` | timeline items of the SDK to `model::Item` |
| `room_watch.rs` | decisions about the open room: read receipts, polls to read, pictures to fetch |
| `stable_polls.rs` | polls in the event formats the SDK does not tally |
| `open_polls.rs` | the open polls an account has not voted in, for a list of them (the terminal's `/polls`, the screens' "Open polls" page): read from the local message cache as the search reads it (`open_polls`: each room's poll starts, answers and ends by their event types, all three formats), tallied by `stable_polls` (`waiting`, over raw events: in a room that is or may be encrypted only what came encrypted counts, a redacted event for nothing, an edit by its author gives the question); what this mothrix sent about a poll counts before the cache has it (`sent_vote`, `sent_end`, kept by the backend's `Session`); `Accounts` asks every account shown and puts their answers together, numbered as the searches are (a late answer to an earlier asking is dropped), and says while one is missing (`waiting`); the words every front end says with the list (`SCOPE`, `NONE`, `LOOKING`); `model::OpenPoll` is one of them, without counts or voters |
| `verify.rs` | emoji verification, with own devices and with other people |
| `model.rs` | the plain data the front ends show; `Conversation`, a room and the thread in it that something is written into |
| `message.rs` | the rules about one message, alike in both front ends: what can be done to it (`offered`), what copy takes (`copy_text`, `copyable`), which link "open link" opens and whose preview shows (`link`, `preview_link`), who an @-word is for (`mention_query`, `mention_matches`), which answers a vote sends, what a new poll needs, a message as it goes into the box to be edited (`as_typed`), which reaction counts as an emoji taken (`takes_emoji`), other people's words made fit for printing past the drawn screen (`for_terminal`), and the words said around messages for every front end: who read one (`read_by_line`, `read_by_names`, `read_by_count`), its thread (`thread_line`), who is writing (`typing_line`) |
| `mentions.rs` | the `@Name`s of a text that were completed from the member list, alike in every front end: which go out as mentioned (`kept`: a name inside code is none; of several people of one name the ones completed last, so a front end adds every completion to its list, also one it has), who each stands for (`each`, for the links), and a sent message's made what was typed again (`of_html`, `typed`: `Item::mentions`), so that an edit keeps them |
| `member.rs` | the rules about one person of a room's info, alike in every front end: what may be done to them (`offered`: a chat, verifying, a role, removing, banning, letting back; nothing of it to oneself but a lower role, removing and banning only below one's own level, letting back with the ban and the kick level), why not (`refused`, a `Refusal` each front end words), what is asked first (`question`, `questions`: removing and banning) |
| `drafts.rs` | drafts, alike in both front ends: `Drafts`, what was written and not sent by conversation (room key, and thread); what may be kept (`keepable`: no `/recover` with its key, by `composed`); keeping, taking, clearing, a left room's with its threads', a profile's (`forget_profile`); the list of them to choose one from (`ClientState::draft_rows`, `DraftRow`: room, account, "in a thread", text; by room name; the terminal's `/drafts`, the screens' "Drafts" page). `ClientState` holds them (`state.drafts`); each front end keeps its own file through it (the terminal's `state.json`, the screens' `screens-drafts.json`), keyed by room alone or `room|thread`; the screens are told the draft with the conversation (`opened`, the snapshot's `draft`) and only tell Rust the box's text |
| `reminders.rs` | reminders, alike in every front end: `Reminders`, the messages to come back to (room key, the thread it was shown in, event id, when due, when made, and who wrote the message and its words in one line as they were then, `Said`, for the iPhone's notification) as each front end's file keeps them (the terminal's `state.json`, the screens' `screens-reminders.json`; a damaged or later shape reads as what it has of them), on this device only; the times offered and what each means (`When`, `choices`, with the time and its zone handed in: a front end's `Clock`), a time of one's own as it is typed and read (`typed`: a time of day, a day or both, said back in words as `Typed::when` before it is taken, or refused with a sentence that says what to type; no front end reads a date itself), the day it is for a screen's calendar (`Clock::today`), one reminder per message, which are due and told once per run (`ClientState::reminders_told`, `Reminders::next_due` for a front end's timer, which reads no store), when one is due in words (`due_line`), the list's rows (`reminder_rows`), why one cannot be gone to (`reminder_gone`: nothing else opens then); `ClientState` holds them (`state.reminders`, `reminders_dirty`), and `leave` and `forget_profile` take theirs |
| `composed.rs` | what the message box's text is, alike in every front end (`Composed`): a message as it goes out (its text, an emote with `/me`, one slash of `//` taken off), a command (`/name argument`) or nothing; an edit is text but for `/me` (`Composed::edited`). And what is asked of the box's text: may it be kept (`keepable`, no secret), is the room told that one writes (`typing`), from where it is checked (`words_from`), a message given back as it would be typed (`as_typed`) |
| `forward.rs` | forwarding: what the copy of a message says (who wrote it, without the HTML it came with), and taking its file along to the homeserver of the account that sends the copy (`carry`) |
| `features.rs` | `Features`: what an account's server offers, all of Matrix or (IServ mode, the config's `iserv` by profile, `Account::iserv`) what IServ's messenger has: spaces, new threads, a room's notification setting, new rooms and chats, encryption; every front end asks `ClientState::features`/`room_features` before offering one, and `message::offered`, `member::offered`, `RoomSettings::rows` and `Sidebar` take it; the screens get it with each account (`AccountShown`) |
| `prefs.rs` | `Prefs`: the preferences, with their defaults |
| `pref_rows.rs` | the preferences as rows of a settings page, alike in every front end: each one's label, note (what to know first), group, where it shows (`FrontEnd`: terminal, desktop, iPhone; `DEFS`), what it is now in words and what it may become (`Kind`: a switch, choices, a number, text); `change`, a row's key and a value it offers made a change of `Prefs` (`ClientState::set_pref` goes by it); `WITHOUT_ROW`, the preferences no row changes |
| `keys.rs` | the keys the user can change: each one's name, where it works (`Place`), built-in keys and words (`BINDINGS`); keys by their canonical names (`canonical`), which may not be given (`refused`), and the config's `[keys]` resolved (`resolve`) for the terminal and the desktop GUI alike; a key as the screen shows it (`label`: "Alt+↑") |
| `config.rs` | the config file; `Shown` is what of the UI it keeps; the proxy rules (`proxy_rules`: the config's proxy or the environment's, each for what it is for, `NO_PROXY`) and the HTTP clients that go by them (`http_client_at` for what is not Matrix, `matrix_http_client` for the SDK) |
| `omarchy.rs` | the colours of Omarchy's current theme (its `colors.toml`, Omarchy 4 and 3) as the theme `omarchy` (followed through `theme_files.rs`) |
| `theme_files.rs` | the themes other programs keep, followed while running: Omarchy's, and each file in the themes folder (`~/.config/mothrix/themes/NAME.toml`, a `[[themes]]` entry without its name; Noctalia's template for it is in `packaging/noctalia/mothrix/`); `stamp` says when to read them again, `watch` (both front ends run it) reads them when it does |
| `theme_choice.rs` | `ThemeChoice`, which theme is shown, held by both front ends: the name chosen (kept while its theme is not there) or none (then the first followed theme, else the default), all themes in one order (followed, built-in, own; a followed one wins over an own one of its name), going round them (`step`), what a change of the followed ones changes (`follow`), and the name the config keeps (`saved`: empty for none) |
| `theme.rs` | the colour themes, built in and own (`[[themes]]`), as plain `#rrggbb` colours; a sender's colour |
| `sidebar.rs` | the room list: sections, order, folding, filters, its lines (`Sidebar::lines`); `Folds`, the fold state |
| `room_key.rs` | `RoomKey`, how the front ends know a room: made from an account's prefix and a room id (`of`), never handed to the SDK; the types that carry rooms between a front end and a backend name them by it or by their ids |
| `room_list.rs` | what the user does to the room list, with its rules (`impl ClientState`): fold a line, unfold all, the unread view and the own sections it lists too (`keep_section_unread`), one account alone, a room into an own section or moved among its rooms (`Moved`), a pin, the room above or below the open one (`neighbour`), the next unread chat of the list as it is (`next_unread`), rooms found by name in the list's order (`find_rooms`: the terminal's filter and Enter, the screens' "Find a room"); `ClientState::sidebar` builds the `Sidebar` |
| `catch_up.rs` | catching up, alike in every front end (`impl ClientState`): one pass through the chats that are unread in one account or own section with its subsections (`Scope`; `catch_up_scope` reads a name) when it starts (`catch_up_start`), in the list's order, kept as it was then (`CatchUp`, in `ClientState`, never on disk): going on (`catch_up_next`; `next_unread_step` is what "next unread" does, with or without a pass), the next chat passed by unopened (`catch_up_skip`), the end and what became unread meanwhile (`Ended`), the second pass over that (`catch_up_again`), giving up (`catch_up_stop`); each a `Step` with core's words (`notice`), and the pass as it is shown (`catch_up`, `Progress`: "School: 3 of 12", the chat that is next) |
| `inline.rs`, `codeblock.rs` | Markdown as shown in messages |
| `preview.rs` | pictures made small for showing |
| `emoji.rs` | finding emoji by short name (`:name`), all of them by group (`all_groups`), a picker's search (`search`, `rank`: every word typed, whole words before starts before insides, favourites first among equals; the terminal's picker and the screens' emoji page, through `find_emoji`), and `Usage`: the ones the user takes most (`emoji.json`) |
| `room_settings.rs` | a room's settings (who may join, who reads the history, encryption, the level each permission needs) and the rules of who may change which, and which roles one may give (`RoomSettings`); a member's role in words (`role_name`, and `listed_role` beside them in a list, in every front end; the role itself is `model::Role`, by the level); in `RoomDetails`. Its rows as every front end shows them (`rows`): each choice with what it means and whether to ask before it, a note where a row cannot be changed; a choice made a command (`change`) |
| `push.rs` | pushers: where the homeserver sends push notifications for phones (`mothrix pushers`, the iOS app) |
| `store_key.rs` | the passphrase of an account's store, in the system keyring (`session.json` says `"store_key": "keyring"`), or handed over by the iPhone app from its Keychain (`"app"`) |
| `fold.rs` | text made alike for finding it: lower case and base letters (`fold`: "noel" for "Noël", "strasse" for "Straße"), and looking for what was typed (`has`, `starts`: an umlaut also as ae, oe, ue); the message search, finding a room, forwarding and @-words go by it |
| `folders.rs` | where mothrix keeps its files; an app (iOS) names one folder for all (`set_root`); `keep_private`, which every front end calls at its start: the data and cache folders closed to others, and the attachments opened (`cache/media`) and pictures pasted (`cache/pasted`) more than a day ago deleted |
| `format.rs` | Markdown formats for the message box: at the cursor (`apply`, the terminal's format menu) or on a selection (`apply_to`, the app's screens) |
| `toast.rs` | notifications on Windows (toasts) for both front ends, and registering mothrix's app id for them |
| `changelog.rs` | `CHANGELOG.md`, built in (`TEXT`), as releases of headings, paragraphs and list items (`releases`), without each release page's first paragraph (its files): the app's and the desktop GUI's "What's new" (`Action::Changelog`) |
| `art.rs` | the text moth (the start screen when pictures are off or there is no room), and which part of it takes which colour |
| `sections.rs` | own sections: `OwnSections`, every change to them and their rules; each as a row to change it by (`rows`, `SectionRow`: how deep, whether the unread view lists it, picked or with its parent, which way it moves among its siblings); in each account's account data (`de.tmrk.mothrix.sections`): an account's share, merging, `Sync` (used by `Accounts`), `Watch` (what of the store's content is news), `Said` (what an account says it stores) |
| `update.rs` | updates of the terminal client and the desktop GUI from GitHub releases: looking, checking the signed `release.json` against the built-in key (`release_key.pub`), downloading, putting the new program in place; `Build` says what a build may do |
| `update/watch.rs` | the watcher of releases, for both programs: when to look (10 s after the start, then daily by the wall clock, polled every 15 minutes; while the preference wants it), what is known (`Known`) and told once, `/update` and the GUI's press (install, look first, or say why not), one install at a time, looked for again right before; `Watch` (the rules, time handed in) and `run` (with a `Clock` and `Releases` given in, tested with fake ones); the front ends word its `News` |
| `checking.rs` | checking the message box, alike in both front ends: `Checking` keeps the text and cursor, when typing counts as paused (`PAUSE`), what LanguageTool was asked (`Request`, built from the preferences as they are; another server forgets what the last said) and answered (stale answers dropped, a failure said once), the words never marked and the room's names, the dictionaries; its `marks` (char ranges, with corrections) are what the front ends draw. Also `words.txt` (`read_words`, `remember_word`) and loading the dictionaries (`load`, `Loaded`) |
| `search.rs`, `spell.rs`, `languagetool.rs` | what their names say |

`crates/mothrix-tui/src/`:

| File | What is in it |
|------|---------------|
| `main.rs` | arguments, state files, the main loop, snapshot mode |
| `notify.rs` | desktop notifications, and clicks on them in kitty and on Windows |
| `paste.rs` | Windows, which has no bracketed paste: keys that come right after one another (`QUIET`) with text after an Enter are one pasted text (`burst`), so a pasted line break does not send |
| `config.rs` | the config file, and how it maps onto `App` and back |
| `app.rs` | `App`: state, keys, mouse, slash commands |
| `app/sidebar.rs` | the room list: lines ready to draw, and its cursor (`Cursor`: on a room or a header; a key about a room asks `room_under_cursor`) |
| `app/overlay.rs` | which dialogs are open: the stack, keys and pasted text to the top one |
| `app/settings.rs` | the settings dialog: core's preference rows (`Setting::Pref`, by key) in the terminal's order, between its own rows (theme, keys, accounts, spelling languages); a change through `ClientState::set_pref`, and what the terminal does about it by what changed (`after_prefs`) |
| `app/suggestions.rs` | the popup above the message box (commands, files, @, emoji, spelling) |
| `app/select_text.rs` | copying part of a message: a drag over the conversation and a double-click on a word (on what `ui::draw` recorded of it, `ScreenText`), and the `v` dialog (`TextSelect`) |
| `app/spell_languages.rs` | the spelling languages dialog (the settings' row): installed and downloadable dictionaries, ticking (`spell_languages`, a preference) and downloading; dictionaries loaded again at once (`Effect::LoadSpelling`) |
| `app/emoji_picker.rs` | the emoji picker dialog: the grid by group, or what core's `emoji::search` found for its search line; reacting or putting one in |
| `app/actions.rs` | what can be done to the selected message, with keys and labels |
| `app/format_menu.rs` | the format menu (`Alt+M`, `+ format`), and double-clicks opening files and pictures (tests) |
| `app/help.rs` | the help dialog (`Alt+H`, `?`, `/help`): the keys that can be given elsewhere (with the user's) and slash commands from their tables, the rest written there |
| `app/keys_dialog.rs` | the keys dialog (settings, Keys): a key pressed is given to the row's binding (`keys::bind`), saved as the config's `[keys]` (`App::key_config`) |
| `app/dialogs.rs` | search, the corrections popup of the message box (over core's `checking`), sections, the room menu |
| `app/effects.rs` | `Effect`: what `App` asks of the world outside |
| `app/viewport.rs` | which lines of the conversation are in view |
| `app/accounts.rs` | the accounts dialog, and `App` as the accounts' `FrontEnd` |
| `app/roominfo.rs` | the room info dialog: people, invite, remove, ban and let back, roles |
| `app/info_panel.rs` | the open room's info beside the conversation (`Alt+I`): its state (`InfoPanel`, the room info and the settings as a second page, whose keys and clicks find their state there or in the dialog), following the open room; the columns of the screen (`columns`) and moving the borders (keys, a drag) |
| `app/room_settings.rs` | the room settings dialog (`s` in the room info): a cursor and a chosen one of the core's choices over `RoomSettings::rows`, set with Enter through `change` |
| `app/edit_history.rs` | the versions of an edited message (`h`), asked from the server (`Command::EditHistory`) |
| `app/drafts_dialog.rs` | the drafts dialog (`/drafts`): core's `draft_rows`, the texts only after `t`; Enter or a click opens the room and the thread the usual way (`open`, `enter_thread`), which brings the draft into the box |
| `app/reminders_dialog.rs` | the reminders dialog (`/reminders`, and `m` on a message, which shows only the times): core's `reminder_rows` and `choices`; Enter goes to the message (`go_to_message`, in a thread `enter_thread` and `jump_to`), `d` dismisses, `r` asks for another time; under the times "Another time…" is a line to type one into (`Choosing::typing`), read by core at each key (`reminder_typed`, drawn under the line) and taken with Enter where it is a time; one that is gone opens nothing; `tell_reminders` says what came due (the main loop calls it every round) |
| `app/polls_dialog.rs` | the polls dialog (`/polls`): asks the accounts (`Command::OpenPolls`) when opened, lists what they answer (`ForFrontEnd::OpenPolls`, the cursor kept on its poll), with core's scope line; Enter or a click opens the room at the poll's message as a search hit (`go_to_message`, over `ClientState::open_hit`) |
| `app/updates.rs` | new releases as the app shows them: the watcher's news in words, `/update` (`Effect::Update`, to the watcher), the settings row (the main loop runs the watcher and restarts) |
| `accounts_tests.rs` | `Accounts` serving `App`, against stand-in backends |
| `backend.rs` | crossterm's backend, writing wide characters so that every terminal puts them where ratatui did (emoji with VS16 are two columns in some terminals and one in others) |
| `ui.rs` | drawing; records the clickable regions (`app.hits`) while drawing |
| `ui/conversation.rs` | the conversation's layout: messages as rows at a width, with click targets and picture rows (`Layout::of`, tested without a screen); `can_expand` |
| `input.rs` | the text field |
| `keys.rs` | core's keys as the terminal's key presses: each binding's `Act` (`act_named`), `BINDINGS`; `Keymap`, the keys as the config's `[keys]` leaves them (a key named there replaces the built-in ones, and is taken from others where both work); `bind`, a change from the keys dialog |
| `theme.rs` | the core's themes in ratatui colours (`App::theme`, made from `App::themes`, core's `ThemeChoice`) |
| `pictures.rs` | `Pictures`: the pictures on the terminal, which way they are drawn (`Graphics`), their rows in a layout (`drawn`), what to write to the terminal for them (kitty copies, the Sixel repaint) |
| `kitty.rs`, `sixel.rs` | the two picture protocols' escape sequences |
| `menu_entry.rs` | the bare release binary (Linux) puts its menu entry, icon and man page into `~/.local/share` at each start; the `.deb` and PKGBUILD install them themselves |
| `logo.rs` | the logo on the start screen, as a picture under the key `mothrix:logo`; its edge fades (dithered for sixel and blocks) |

`crates/mothrix-ffi/` (the iOS app's Rust side):

| File | What is in it |
|------|---------------|
| `src/lib.rs` | the UniFFI interface: `Mothrix` (start, `act` with JSON, a `Listener` for JSON events), `notification` for the extension, `respond` (a notification's actions) and `share` (the share extension), each with its own short-lived client; the accounts' task and the `Effect`s carried out |
| `src/view.rs` | `View`: what the app shows; the accounts' `FrontEnd`; `Action` in, `Event` out (JSON, `{"type": …}`) |
| `src/cleaned.rs` | `Cleaned`: other people's words made fit for the screens (`shown`), as every `Event` field of them is typed; `Words`, which fields of a type are words |
| `src/rich.rs` | a message's Markdown as runs and code blocks (the terminal's parser) |
| `uniffi-bindgen.rs` | writes the Swift bindings: `cargo run -p mothrix-ffi --bin uniffi-bindgen -- generate --library target/debug/libmothrix_ffi.so --language swift --out-dir DIR` |

`ios/` (the iPhone app; built on the Mac, see [docs/ios.md](docs/ios.md)):

| File | What is in it |
|------|---------------|
| `build-rust.sh` | mothrix-ffi for iPhone and simulator as `build/MothrixFFI.xcframework`, the bindings in `Generated/` |
| `project.yml` | the Xcode project (XcodeGen): the app, the notification and share extensions, the tests |
| `App/MothrixApp.swift` | the start screen until Rust is up, then the nsh screens (`ui/`); push permission, notification taps and actions |
| `App/NshHost.swift` | the nsh screens' host: every event of Rust to them as JSON, their actions back; what only the system does (pickers, camera, voice, share sheet, Quick Look, the version and the log) |
| `App/Models.swift` | what of Rust's JSON events the app reads itself, as Swift values |
| `App/Store.swift` | starts mothrix-ffi, keeps what push, the icon's number and the share extension need, sends actions; push token to pushers |
| `App/Look.swift`, `App/Capture.swift` | the start screen's colours and moth; recording voice messages |
| `Shared/StoreKey.swift` | in the app and both extensions: the stores' passphrase, made once and kept in the Keychain (the app group's access group), handed to Rust (`store_passphrase`) before anything starts |
| `App/DateTimeSheet.swift` | iOS's wheels for a date and time (a reminder at a time of one's own): the host call `pickDateTime` (`platform.ts`), answered as the screens' calendar says a pick ("2026-12-24T15:30", the phone's time), "" when given up; the desktop has no such call and shows the calendar |
| `App/Alarms.swift` | reminders while the app is not in front: the ones still to come, as Rust tells them (`reminder_alarms`, all of them each time), scheduled with iOS as notifications of the app's own, those no longer named taken back; a tap opens the message (`Store.openReminder`, once its room is listed) |
| `Shared/Badge.swift` | the number on the app's icon: one count per account in the app group's settings, written by the app (its unread chats) and by the notification extension (what each push says), shown as their sum |
| `Share/ShareViewController.swift` | the share extension: rooms from `share-rooms.json` (the app writes it), sends through Rust's `share` |
| `NSE/NotificationService.swift` | fetches and decrypts the message a push is about |
| `MothrixTests/` | decoding the JSON samples `mothrix-ffi` writes (`MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi`; without it that test fails when they are out of date). `ui/protocol.test.tsx` feeds the same samples to the nsh screens (`nsh test ui`) |

`.forgejo/workflows/ios.yml` builds and tests it on the Mac's runner; by
hand, with "testflight", it uploads to TestFlight.

How a feature usually goes in: a `Command` and/or `Update` variant in
`matrix.rs` (core) and its handling there; for an `Update`, where it goes
in `ClientState::take` (and its `ForFrontEnd` variant, which both front
ends then match; their tests hand updates in with `tell`); state and keys in `app.rs` (or a file
under `app/`); drawing in `ui.rs` with a `HitAction` for the mouse; a test
next to the logic and one in `ui.rs` that renders the screen and clicks.

## Things that are not obvious

- **Room keys.** Inside the UI a room is known by a key (`RoomKey`,
  `room_key.rs`): its id, with `profile/` in front for every profile but
  `default` (see `accounts.rs`). The config's sections and the drafts
  hold these keys; written down a key is its text alone. Never hand a key
  to the SDK: no SDK call takes a `RoomKey`. What carries rooms between a
  front end and a backend (`Command`, `Update`, `RoomEntry`,
  `Conversation`, `RoomDetails`, `SearchHit`, `Section`) is generic over
  how it names them, keys by default, ids (`String`) in the backend:
  `Accounts::deliver` makes an update's ids keys (`Update::map_rooms`),
  `Accounts::send` a command's key an id (`Command::map_room`); both
  list every variant, so a new one has to say. Only these, the sections'
  merge and the iPhone's notifications make a key (`RoomKey::of`). A command that names no room goes to the open room's account
  (`ClientState::active_account`), unless the action was about another
  account (a dialog of one, another account's room info): then the
  front end wraps it as `Command::To { account, command }`, and
  `Accounts::send` unwraps it (and drops it, with a notice, when that
  account is gone). `Accounts` tests run against stand-in backends (a
  pair of channels, see `accounts_tests.rs`), no server needed.
- **Clicks.** `ui.rs` pushes `Hit`s while drawing; later ones win.
  `ui::draw_overlays` covers the screen with a "close" (or "blocked") hit
  before each dialog; the dialog then pushes its own targets.
- **Dialogs** are `Overlay` variants on a stack (`App::overlays`, in
  `app/overlay.rs`); the top one gets every key, paste and click. A new
  dialog is a new variant: the compiler then asks for its keys, paste and
  drawing. Reach its state with `app.overlays.get_mut::<T>()`.
- **A dialog nobody sees answers nothing.** Where a terminal is too
  small for the dialog on top, or for all it asks about (the seven
  emoji), drawing says so (`ui::unseen`, which `ui::dialog` calls) and
  sets `app.overlay_unseen`; `overlay_key` then hands it only Esc (the
  recovery key's not even that: it is shown once, and waits for a
  terminal it fits into). A dialog drawn without `dialog()` has to call
  `unseen` itself.
- **Invitations** are joined by opening them, so `ClientState::open`
  asks first (`Opening::Invitation`) and joins on the next open soon
  after; both front ends get the rule by calling it. `open` is for what
  the user did (a key, a click, a tap). A room that opens by itself (the
  one open last time, one that waited to be listed) goes through
  `ClientState::show`, which asks too but never joins. A room a command
  asked for (`Update::GoTo`) opens without asking, and so does one the
  front end asked about itself (`ClientState::accept`, the iPhone's
  "join").
- **A new key** is an entry of core's `keys::BINDINGS` (where it
  works, its built-in keys, its words) and its `Act` in the terminal's
  `keys::act_named`, handled by matching the `Act`
  (`keymap.act(place, &key)`), never the key itself: then the keys
  dialog, the config and the help have it by themselves, and a test
  checks that no built-in key meets another where both work. Keys that
  stay as they are (moving, `Enter`, `Esc`) are matched as keys and
  written into the help's tables (`app/help.rs`); slash commands
  (`COMMANDS`) appear there by themselves.
- **A new setting** is a field of `Prefs` with its default (`prefs.rs`;
  `app.state.prefs` holds them, the config file stores them as they are)
  and its row in core's `pref_rows.rs`: a `Def` in `DEFS` (label, note,
  group, the front ends it shows on) and its words and `Kind` in `row`
  (a test fails for a field with neither a row nor a place in
  `WITHOUT_ROW`). The terminal shows it once `Setting::ALL` names it
  (`Setting::Pref("key")`, where it goes in its order; a test holds the
  two lists to each other); the app's screens list every row they are
  sent (`Settings::rows`, drawn by `ui/src/Settings.tsx`), so a new one
  needs nothing in Swift or TypeScript. Every change, the terminal's
  too, is `ClientState::set_pref` with the row's key and a value it
  offers (`pref_rows::change`: a switch's other side, a choice's value,
  the number, the typed text; then `Prefs::with`), which the screens
  send as `Action::SetPref`. What follows from a change in every front
  end (asked link previews, typing notices) is
  `ClientState::prefs_changed`; what follows only in the terminal
  (pictures drawn another way, spelling checked again, the room list
  scrolled up) is `App::after_prefs`, by what differs. Snapshot mode
  never saves the config.
- **Effects.** Everything `App` wants done outside (commands that came
  up outside a key press, terminal sequences, notifications, clipboard,
  saving, quitting) is an `Effect` and leaves through `take_effects()`,
  in order. `on_event` returns only the commands the event itself
  caused; many tests match those exactly. `run_tui` and
  `snapshot_effects` in `main.rs` each carry effects out with one
  exhaustive match.
- **Notifications** in kitty use its OSC 99 protocol (`notify.rs`). The
  terminal's answer to a click comes in as keys (Alt+`]` …); the
  `ClickReader` takes it out of the input before `App` sees it.
- **One account, one process.** The SDK's store (and its encryption
  keys) must not be opened by two programs at once. `matrix::account::restore`
  and signing in take a lock on the profile's folder (`hold`), so a
  second mothrix leaves that account out and says why. The iOS app and its
  notification extension do share a store: `matrix::account::share_stores` turns
  that lock off and the SDK's cross-process locks on.
  So the app must hold nothing of it while iOS suspends it (iOS kills it,
  `0xdead10cc`): in the background the app calls `Mothrix::pause`, which
  stops every account's sync, its send queue, and the backend's timers,
  lanes and picture downloads that read or write the store
  (`Command::Pause`, `Accounts::pause`, the `paused` watch in
  `matrix.rs`; `unless_paused` gives up what is on its way), then
  closes the stores (`Client::pause`: it waits for what is being
  written; what the SDK's own tasks write later is refused until
  `Command::Resume` opens them, `Client::resume`). Commands that come
  meanwhile wait in the backend's loop for `Resume`, in order (`holds`:
  a tapped notification opens its room before the app is in front
  again). Each pause has a number, which its answer (`Update::Paused`)
  brings back: the late answer to a pause the app came back from does
  not count for the next. What a lane has begun (`Lanes`) and the
  notifications' answers under way (mothrix-ffi's `Responding`) are
  waited for before the stores close, for some seconds (`PAUSING_LANES`,
  `TURN`); a reset that waits for its approval in the browser may take
  longer, and then fails. Anything new that
  touches the store by itself (a timer, a task) has to wait while
  paused too, or it fails then. A notification's answer through the
  running app opens the stores for itself while paused.
- **What is said of a message outside the conversation** is made in
  core, finished: a room's newest message in one line
  (`Latest::text`, by `message::one_line`: no quote, no Markdown marks)
  with who wrote it (`RoomEntry::latest_line`, the screens' `latest_line`;
  a notification's text goes by it too), and a notification's text
  (`client_state::Notification::body`). The front ends and the desktop
  engine show these as they are.
- **What a message is, the screens are told.** Whether it goes on
  under the name above it is `message::continues` (the terminal's layout
  and the app's `Message::continues` both go by it); a voice message is
  `Item::voice`; the pinned view is `Opened::pinned`; its text as it
  goes into the box to be edited is `Message::as_typed` (an emote with
  its `/me`, core's `composed::as_typed`), never the body. Join and leave
  lines the preferences ask not to show never reach the app's screens
  (`Message::of`). No screen matches a message's text or the thread's
  name to find these out. What is said around it comes in Rust's words,
  as the terminal says them, and only where the preferences want it:
  who read it (`Message::read_by_line`), its thread (`thread_line`), a
  link's preview (`preview_link`), who is writing (`Event::Typing`'s
  `line`); a preference that changes them tells the conversation again.
  On the nsh screens what a row holds is `ui/src/rows.ts` (`rowOf`, a
  model without views): its kind (words or a file, a picture, a poll, a
  line, a date), its badges (pinned, the warning, edited, its time), the
  lines under it and its menu, one entry per flag of `can` but `vote`
  (`NOT_IN_MENU`), with what each does (`Does`, carried out by
  `Conversation.tsx`). Every kind of row has them all, so a new flag or
  badge goes there once (`ui/rows.test.tsx` fails on a flag without an
  entry).
- **What may be done to a person** of a room's info is
  `member::offered` (core): the terminal's keys, buttons and notices go
  by it (`member::refused`), the screens get it per person
  (`admin.members[].can`, and `ask` for what to ask first). No front
  end decides it from the room's `can_kick` and `can_ban` alone.
- **What a message is trusted for.** `Item::warning` says why one is
  not what the others of its room are (in an encrypted room: it came
  unencrypted, or its sender does not hold; from the SDK's shield, in
  `convert`); every front end shows it. A quote in front of a message's
  text is a reply only where the quoted message is among what is loaded
  (`convert::with_quotes`): the text alone is its sender's word.
- **The accounts' threads have a large stack** (`WORKER_STACK`, every
  runtime that runs them): the SDK's HTML sanitizer calls itself once
  per nested tag, and a message of some thousand ended the program on
  Tokio's two megabytes. A new runtime takes it too.
- **Other people's text on the screen.** Names, messages and topics go
  into ratatui as they are; `ui::scrub` takes control characters and
  bidi overrides out of the finished screen, so no drawing code has to.
  Anything written to the terminal past ratatui (`notify.rs`, pictures)
  has to encode what it sends itself. The app's screens draw what
  they are given, so every field of an `Event` (and the snapshot) that
  carries words from outside (names, messages, topics, a web page's
  title, what a server said) is `Cleaned` (`cleaned.rs` in mothrix-ffi),
  which only `cleaned::shown` makes: a new field of words is declared
  `Cleaned<String>`, or a core type in it gets its `Words` (the `words!`
  macro names every field, so a field added in core does not compile
  until it is said whether it is words). Ids, keys and addresses stay
  strings. `no_event_carries_others_words_unclean` sends a hostile
  string through every kind. The command-line modes print a
  server's or another person's words through `message::for_terminal`
  (`plain` in `main.rs`).
- **Drawing goes through `ui::put`,** never `frame.render_widget`:
  ratatui panics on a rect outside the screen, and a dialog laid out for
  more rows than a low or just shrunk terminal has must only lose them.
  `ui::line_at` gives a dialog's row, or nothing where it has none.
- **Private files.** What holds tokens, drafts or decrypted attachments
  is written with `folders::write_private` (owner-only, whole or not at
  all) into a `folders::private_dir`. It writes through a link (a
  `config.toml` kept with one's dotfiles), and in place where no file
  can be made beside the target. Deleting an account's files is
  `matrix::account::forget`, which leaves the lock file: the lock is on that
  file. Whether a profile holds an account is `account::has_session`
  (the file is there), not whether the session can be read: a damaged
  one still has a store with keys beside it. An account that is on disk
  but did not start is removed with `Accounts::remove_left_out` (the
  iPhone) or `mothrix logout`; both end in `account::logout`, which signs
  the device out with the session file's token alone where the store
  does not open, and says when the server could not be told.
  `Config::read` tells a missing config from a broken one; who
  saves the config or needs its proxy uses it, never `load`.
- **Where a command waits.** `Session::handle` (`matrix.rs`) lists every
  `Command` and says which of three ways it goes: what uses or changes
  the conversation followed is done in the backend's loop, in order;
  what changes something on the server for a room by its id or for the
  account (invite, rename, join, key backup, forwarding into a room)
  goes to `account_lane`, in order among themselves, so that a slow
  server holds up only these; lookups get a task each. A new command
  has to be put into one of the three there. A fourth way is for events
  the timeline's queue cannot send (a vote or a poll's end in a format
  the SDK has no type for): `beside_lane`, one after the other.
- **What the message box holds is read in core** (`composed.rs`): the
  terminal's `submit`, the view's `Send`, `Reply` and `Edit`, drafts,
  spelling, LanguageTool and typing notices all go by `Composed`; nothing
  else looks at a leading `/`. A message goes out with its `emote` said
  (`Command::Send`, `Reply`, `Edit`): the backend does not read `/me`.
  The terminal runs its commands (`App::run_command`); the view carries
  out `/recover KEY` and refuses the others, giving the text back
  (`Event::NotSent`), so a command line never reaches a room. The
  screens tell Rust the box's text for typing notices (`Action::Typing`),
  and Rust decides.
- **What writes into the conversation names it.** `Send`, `SendFile`,
  `SendVoice`, `CreatePoll` and `PasteImage` carry the room and the
  thread they were written in, `into` a `model::Conversation`
  (`ClientState::conversation`), and the backend refuses them when that
  is not what it follows (`matrix::written_into`): after a thread failed
  to open it follows the room. A refused message's text comes back
  (`Update::NotSent`, with its `Conversation` and why), and so does a
  message's, an answer's or an edit's that the SDK's send queue did not
  take (`matrix::give_back`), each with whom it mentions. A new command of this kind does the same.
- **What the app's screens are told** (`View::take_events`): what
  differs from what they were told (accounts, room list, what is open,
  settings) comes first, then the rest. When another conversation is
  shown, `opened` comes first and its whole timeline right after it
  (empty until the account sends one); a screen switches rooms only on
  `opened` and drops a timeline of another conversation. Every action
  the screens send carries the conversation they showed (`in_room`,
  `in_thread`: `view::Place`); `Action::writes_into_conversation` (it
  lists every action) says which are refused where that is no longer the
  one open, and among the pinned messages (`send` and `reply` only when
  their text is a message), so a new action has to say. `forward` is
  refused there the same way (`View::act_in`): the message is read where
  it is shown; so is `toggle_pin`, and the backend pins only a message of
  the timeline it follows. On the nsh screens the events'
  types and what each does to the screens' state are `ui/src/protocol.ts`
  (`reduce`: state and event in, state and effects out, nothing else);
  `bridge.ts` keeps that state as signals and sends the actions (written
  by hand), through the platform's transport (`platform.ts`: the Swift
  host; `desktop/engine.ts`: the engine). A new event needs its case
  there and in `ui/protocol.test.tsx`, which feeds every sample through
  `reduce` and fails on a kind it does not know or a field renamed.
  The screens change that state only through `reduce` too
  (`bridge.apply` with one of protocol.ts's `Local` inputs: a notice
  gone, the recovery key kept, a message revealed), never by setting a
  signal: `bridge.ts` hands them out to read only.
  What the screens ask whose answer comes as an event of its own (a
  search, a room's details, earlier versions, a file to open, push
  targets, rooms to forward to, a message box's `format`, `check` and
  `mention`, whether a new poll is one (`create_poll`, whose page closes
  only on the answer): protocol.ts's `Asking`) goes one way, `bridge.ask`: the
  question gets a number (`asked`), Rust brings it back in the answer
  (the View's `Asked` keeps the last of each kind with what it was
  about, and sends 0 for an answer to none of them, such as a room's
  details sent again for another room), and `reduce` takes only the
  answer to the last question of each kind, which a new question clears.
  A message box asks by its conversation (`by`), so that each box's last
  question is answered (`ui/src/composer.ts`, a model without views,
  drawn by `MessageBox.tsx`, takes only those, never a thread's box's
  over its room's); the emoji page is asked the same way and answered by
  the pick (`picked`), without Rust. A new question needs its kind in
  `Asking`, `asked` in its action (`#[serde(default)]`: without one, the
  answer names none) and its answer event, and a case in `ui/protocol.test.tsx`'s
  `QUESTION_OF`. Link previews are no question: many are asked at once,
  each once by its address (`bridge.askPreview`), and all are kept.
- **Two sync loops.** The SDK's `SyncService` runs the room list and
  encryption on separate connections. Answers the crypto layer queues
  after a message that arrived in a room (verification with another
  person) wait for the encryption loop; `verify::nudge` wakes it. A room
  message can also arrive before its key: event handlers do not see it
  again once it decrypts later.
- **The room list changes through `ClientState`** (`room_list.rs`): a
  front end maps a key or an action onto `fold`, `unfold_all`, `set_unread_only`,
  `keep_section_unread`, `show_account`, `put_into_section`,
  `move_in_section`, `set_favourite` and words what came of it. A line
  says what can be done to it (`Line::foldable`, `Line::own`), so the
  screens do not work that out.
- **A pass through unread chats** (`catch_up.rs`) is `ClientState`'s:
  a front end begins it for a `Scope` (the terminal's `/catchup NAME`
  through `catch_up_scope`; the screens' `Action::CatchUp` from a line
  that says `Line::catch_up`, an account's or an own section's header),
  opens the room a `Step::Open` names the usual way, says a step's
  `notice`, and shows `ClientState::catch_up` (the terminal in its
  status line where no notice is, `App::catch_up_line`; the screens
  over the message box, told with `Event::CatchUp` when it differs).
  "Next unread" (the terminal's key `next_unread`, the desktop's
  `Action::OpenNextUnread`) is `next_unread_step`: the pass's next chat
  while one runs, else the list's. The pass names its next chat before
  it is opened, which is what lets one be skipped unread: opening a
  room reads it, and no step marks a room unread or read by itself. No
  front end keeps a list or a place of its own.
- **What goes with a room or an account** is `ClientState`'s:
  leaving a room is `leave` (closed if open, its drafts and its threads'
  gone), whatever front end; what this device keeps of an account
  beside its files (its rooms in the sections, fold state, drafts) goes
  with `forget_profile`, which `Accounts` calls when it signs one out or
  one signs in fresh under an old name, `View::removed` for one that
  did not start, and `Config::forget_profile` for the CLI. An account
  that is only not running keeps all of it. The terminal's `save_state`
  keeps the drafts `state.json` has of accounts that do not run here
  (another mothrix's, one left out), so a sign-out also takes the
  profile's out of the file (`forget_drafts_on_disk`). A room left on
  another device or by a kick has no update of its own (it only goes
  from the list, which also happens while lists are incomplete): its
  drafts stay.
- **A shell's root reads only what it must.** What the function at the
  top of `App.tsx` reads, it is run again for, and with it every page
  is made anew (the conversation shown: unmounted and mounted, its
  scroll place and what was typed in pages above gone). It read
  `accounts()`, which is told again with every change of an account's
  sync state. Read a `computed` there (`signedOut`), never a list.
- **iOS screens are tried in the simulator** (`dev/sim.sh`, then
  `dev/nsh-sync.sh start` for the screens live; `console.log` lands in
  `~/nsh-dev.log` on the Mac; `xcrun simctl io … recordVideo` and
  `ffmpeg … tile` show what a moment looked like). The Mac's copy
  (`~/mothrix`) keeps files the repository dropped: a build that fails
  on one is that.
- **Fold state** of sidebar sections is kept per account when there are
  several. Only `Folds` (core `sidebar.rs`) knows how it is keyed: a click
  hands back the `action` of a `SidebarLine`, and renaming or removing an
  own section tells `Folds`; never build a fold key elsewhere.
- **Own sections change only through `OwnSections`** (names, subsections,
  tidying), in both front ends and in the sync's merge; the dialogs and
  `View::act` only show what it says. What each section offers (moving
  up or down among its siblings, the unread view's mark, inherited by a
  subsection from its parent) is its `SectionRow` (`OwnSections::rows`),
  which the terminal's sections dialog and the screens (`section_rows`)
  draw.
- **Own sections travel with the account.** The UI keeps one list over
  all accounts (room keys); `Accounts` holds `sections::Sync`, merges
  what an account stores (`Update::Sections`, read at the start and
  watched in the store) into it, and `Accounts::sync_sections` (called
  in every round of the UIs' loops) sends an account its changed share
  (`Command::SetSections`). Nothing is sent before an account has said
  what it stores (`sections::Said`; content this build cannot read makes
  it silent again, and the user is told once). What is written carries
  who wrote it (`by`: device and a time that only grows, made with the
  share in `Sync::to_send`), which is how our own writes coming back
  are told from another device's (`sections::Told::own`): `Sync` passes
  over an older one while a newer is on its way, and the backend gives
  up a write that has not reached the server when another device's
  content is told (`matrix::watch_sections`), since it is a picture from
  before that. Snapshot mode only reads. The config file keeps a copy; fold state stays per device.
  Signing an account out takes its rooms out of the sections and its
  fold state away.
- **Unread counts** are the larger of the server's and the SDK's own
  (it counts from the events it saw, and misses some in rooms it does
  not follow; the server cannot see mentions in encrypted messages),
  plus the "marked unread" flag;
  an open room sends a threads-included read receipt and clears the flag.
- **Polls** exist in three event formats; mothrix keeps its own tally for
  all of them and merges it with the SDK's (`convert::merge_votes`).
- **Updates** (`docs/updates.md`): only a clean release build looks
  and installs; one built with `MOTHRIX_PACKAGED` set (the `.deb` via
  `just deb`, the PKGBUILD) only tells; a
  build whose version names a commit never looks. Without a public key
  in `crates/mothrix-core/src/release_key.pub` (empty until
  `cargo run -p mothrix-release -- keygen FILE`) nothing looks either.
  `dev/release` signs releases and depends on nothing of mothrix, so the
  signing job builds it quickly. When to look, what is known and told
  once, and one install at a time are core's watcher's
  (`update::watch`), for both programs; each words its `News` (the
  terminal's status line, the engine's `release` line with `say`, which
  the screens show as it is). The desktop GUI updates itself the same way, from
  its engine (`crates/mothrix-gui/src/updates.rs`, `update::Program::Gui`,
  its own file in each release); the iPhone app does not. After installing, Linux `exec`s the new
  program once the terminal is restored (the account locks go with the
  old process); Windows cannot, and says to start it again.
- **Versions** are SemVer, in one place: `[workspace.package] version`
  in `Cargo.toml` (the iOS app takes it from there, `build-rust.sh`). A
  release raises it (and where it is written by hand: `docs/mothrix.1`,
  the PKGBUILD, both `nsh.json`; `crates/mothrix-tui/tests/versions.rs`
  fails until they agree, and until `CHANGELOG.md` has its section) and
  is tagged `vX.Y.Z`; its notes go into
  `CHANGELOG.md` first, and onto the release's page on GitHub with
  `gh release edit` once it is published (the workflow writes only the
  first paragraph). `crates/build-version.rs`
  (the build scripts of both front ends) makes `MOTHRIX_VERSION`: a clean
  build at the release's tag shows "0.2.0", any other build adds its
  commit, "0.2.0 (ce613f6)", "-dirty" with uncommitted changes. The
  terminal shows it in `--version` and the settings dialog. On GitHub a
  pushed tag builds, signs and (once approved) publishes the release
  files (`.github/workflows/release.yml`); Forgejo runs only
  `.forgejo/workflows`.
- `cargo fmt` rewraps code. A scripted edit that looks for exact text
  finds nothing after it; look at the file as it is now.

## The website

https://r1sq.github.io/mothrix/ is the landing page `site/home.html` and
the documents of `docs/` that `PAGES` in `dev/site/src/main.rs` names,
each put into `site/layout.html` (`site/style.css`: the theme "mothrix"'s
colours). `dev/site` (`mothrix-site`, pulldown-cmark alone) makes them
one folder of plain files; `.github/workflows/pages.yml` builds it on a
push to `main` that changes any of it and publishes it with GitHub Pages
(Forgejo has none). A link between documents becomes one between their
pages, a link to another file of the repository one to that file on
GitHub, and headings get GitHub's ids, so a document reads the same on
both. A link to a file or heading that is not there fails the build, and
`the_site_builds` builds it in `cargo test`: a document renamed or a
heading reworded shows there. A new document is listed in `PAGES` to
get a page and a place in the menu; the landing page's words are its
own, written after the README's, and change with them by hand. To look
at it: `just site`, then a server with the folder under `/mothrix/`
(the 404 page's links go from there; `SITE_BASE` says another path, ""
for a domain of its own).

## Trying it against a server

`dev/server.sh` starts a throwaway homeserver in docker (port 16167),
fills it and signs the user `tester` in. Everything goes to `target/dev`.

```sh
dev/server.sh                      # start fresh; "dev/server.sh stop" ends it
. dev/env.sh                       # this shell's mothrix now uses target/dev
target/debug/mothrix                 # the real thing, by hand

python3 -I dev/seed-thread.py target/dev/seed.json     # a thread with replies
python3 -I dev/seed-space.py target/dev/seed.json      # a space with a subspace
python3 -I dev/seed-more.py target/dev/seed.json       # an IServ-style poll vote, Markdown, more rooms
python3 -I dev/seed-presence.py target/dev/seed.json 4 # read receipts, then typing after 4 s
```

`MOTHRIX_DEV_BIND=<this machine's LAN address> dev/server.sh` makes it
reachable on the LAN, for the iOS simulator on a Mac (`dev/mac.sh`,
`dev/sim.sh`; where the Mac is goes in `dev/local.env`, see
docs/ios.md); sign in there to `http://<that address>:16167`.

The other people are amy, ben, cleo, dan and eve, password
`pw-<name>-12345`. A second account for the multi-account views:
`MOTHRIX_PASSWORD=pw-amy-12345 target/debug/mothrix login http://127.0.0.1:16167 --user amy --profile work`.
For two mothrix instances talking to each other (verification), give the
second one its own `XDG_*_HOME` folders.

### Without a person at the keyboard

Snapshot mode syncs for some seconds, optionally presses keys, and prints
the screen as text:

```sh
target/debug/mothrix --snapshot 8 --room lunch --size 100x20
target/debug/mothrix --snapshot 14 --room lunch --say "hello"            # sends a message
target/debug/mothrix --snapshot 14 --room "work/>admin"                  # opens one room, then the next
target/debug/mothrix --snapshot 16 --room lunch \
  --say "keys:/info <enter> <wait> <down> x <wait> y <wait>"           # presses keys
```

In a key script, words are typed and names in angle brackets are keys:
`<enter> <tab> <esc> <up> <down> <left> <right> <space> <f1>` … `<f6>`, `<c-f>` (Ctrl), `<a-s>` (Alt); `<wait>` pauses
two seconds. Keys start two seconds after the room opened, one every 150
ms. `--room` takes the room of that name or key, else the only one whose
name or key contains it (never the first of several); `--say` is refused without
it (the first room of the list would get the message). Leave enough `<wait>`s and
seconds for the server to answer: a result that is "not there" is often
just not there yet. The status line (last line) shows errors.

Colours and pictures do not show in text. `dev/kitty-shot.sh` runs
mothrix in kitty on a virtual screen and takes screenshots into
`target/dev/shots` (sharp pictures, colour emoji; the README's pictures
come from there, with `dev/seed-showcase.py`'s messages);
`dev/xterm-shot.sh` does the same in xterm, which draws Sixel (set
`images = "sixel"` in `target/dev/config/mothrix/config.toml`).

What a real server sends that the test server does not: OAuth-only login,
link previews, separate unread counts for threads. Say so when something
could only be tested here.

## Open

- **mothrix-ios**: see [docs/ios.md](docs/ios.md) ("State"). Not yet:
  SSO sign-in in the app, link previews (unseen), threads' first replies
  (the SDK loads only the latest; `[older]` fetches more). Untried on a
  phone: the camera, a real microphone, the share extension. Of round
  two of the second audit (issue #99) nothing was seen on a phone or in
  the simulator, and its Swift was written where it cannot be compiled:
  `[share …]` for an attachment that is saved and not opened
  (`Event::MediaKept`), a refused message's text coming back
  (`Event::NotSent`), a link's preview asked with its conversation, the
  removal of an account whose store does not open (signing it out with
  its token alone was never tried against a server, in the terminal
  either), the 25 s limit of a notification's Reply. Of the thumb's
  reach (2026-12-14) nothing was seen drawn, only run in nsh's headless
  tests: the unread view from the bottom up (`unread_from_bottom`, an
  inverted `List`: where its `header` and bottom padding end up), a
  room's row pulled sideways (`SwipeRow`), the room's name in the bar
  as a button (`headerTitle`), "next unread" over the conversation, the
  search field above the keyboard. Marking a room unread
  (`Command::MarkUnread`) was not tried against a server. The open
  polls (`/polls`, 2026-12-15) were seen in the terminal against the
  test server, in one unencrypted room with polls of the older format:
  listed, opened, gone after a vote (from here, and once it was in the
  cache), back after the vote was taken back from elsewhere. Not seen:
  an encrypted room, a poll in the standard or IServ's format read from
  the cache (tests only), several accounts, and the screens' page
  (`ui/src/OpenPolls.tsx`), which was only run in nsh's tests. The drafts
  page (`ui/src/Drafts.tsx`, from the search page) and the terminal's
  `/drafts` dialog were only run in tests, never seen drawn on a phone,
  in the desktop's window or in a terminal. Catching up (`/catchup`,
  2026-12-15) was only run in tests too, never against a server: the
  pass's line over the message box (`CatchUpLine` in
  `ui/src/Conversation.tsx`) and the terminal's status line were never
  seen drawn, and "Catch up" in the menu of an account's line or a
  section's header (`WithHeaderMenu` in `ui/src/RoomList.tsx`) was not
  even pressed in a test: nsh's headless tests do not show the system's
  menu, so only what it would send is tested (`passOf`). Whether holding
  a header on the iPhone opens that menu beside its tap (fold, or the
  accounts) is unseen; so is `Alt+N` reaching the terminal in every
  terminal emulator, and the desktop's window. Reminders (2026-12-15):
  `m` on a message, the times and the line after one was taken were
  seen in the terminal's snapshot mode against the test server; the
  `/reminders` dialog, a reminder coming due while mothrix runs, its
  desktop notification, the state file written with reminders, and
  opening one made in a thread against a server were only run in tests.
  The screens' pages (`ui/src/Reminders.tsx`) and "Remind me…" in a
  message's menu were only run in nsh's tests, never seen on a phone or
  in the desktop's window. Whether the iPhone tells this device's time
  zone to Rust (chrono's `Local`, which core's `Clock::Wall` reads) was
  never seen: a wrong zone would move "tomorrow morning". The iPhone
  app hands the reminders to come to iOS as notifications of its own
  (2026-12-16: `reminders::Alarm`, `Event::ReminderAlarms`,
  `ios/App/Alarms.swift`): seen in the simulator with the app in the
  background, the banner at its time and the room opening from it; not
  with the app ended, started by the tap, or on a phone. On the iPhone
  "Remind me…" and "Another time" open iOS's wheels at once, with no
  page of times (2026-12-16, `askWhen`): run in nsh's tests only, the
  wheels coming up as a message's menu closes never seen. A time of one's own (2026-12-15):
  the terminal's "Another time…" line was seen in snapshot mode against
  the test server. On the screens the page, the calendar (nsh's
  `DatePicker`, which has no look of its own: every class it has is set
  in `RemindPage`) and the list of reminders were seen in the iPhone
  simulator (2026-12-15): the sheet comes up from the bottom, stays
  open after a day is tapped, the time is typed on a number pad over
  which the sheet moves, and what was picked is read under the field
  and taken with the button. Not seen: the field with the on-screen
  keyboard open, the desktop window's popup, a phone.
- **Fixes of the seventh review** (issue #121, 2026-12-29) that only a
  phone can show, none of them seen there: leaving the app twice in a
  row, two notifications answered one after the other, key backup set up
  while switching apps, a voice message that a call ends ("interrupted"
  in its bar, `voice_stopped`), and a share of several files that fails
  halfway (only the rest stays on the sheet). A mention in backticks and
  an edit that keeps its mention were seen against the test server.
- **The terminal's accounts dialog** lists the accounts that run. One
  that did not start is named in the status bar at the start and removed
  with `mothrix logout --profile NAME`; the dialog neither shows nor
  removes it (the iPhone app's menu does both).
- **CI items of #98** (the keychain password on `security`'s command
  line and the certificate imported without a fingerprint check in
  `.forgejo/workflows/ios-sign-check.yml`) wait for the Mac: they can
  only be changed where the workflow can be run.
- **OAuth login** (servers without password or SSO login, as matrix.org is
  becoming): not built. The SDK needs the client to register with a public
  web address of the project: that is https://github.com/r1sq/mothrix
  (Cargo.toml's `repository`) once it is published. Needs an account on
  such a server to test with.
- **Binary size**: 96 MB (Linux, stripped). `lto = "thin"` makes it
  larger (99 MB; measured 2026-11-20, 7 min with 4 jobs, 1.7 GB of
  target). Untried: `lto = "fat"` with `codegen-units = 1`, which needs
  more memory to link than the development machine has to spare.
- **macOS and Windows**: fallbacks are in (clipboard, notifications,
  opening files). Runs on Windows 11, cross-compiled
  (`--target x86_64-pc-windows-gnu`, MinGW); its toasts, and bringing
  Windows Terminal to the front on a click
  (`notify::bring_terminal_to_front`), were never seen; nor were a
  paste taken from its keys (`paste.rs`) and keycap emoji drawn as
  circled digits (`ui::keycaps_as_digits`). Never run on
  macOS.
- **Audit of 2026-11-24**: what is left of it is in the Forgejo issues
  labelled `audit`. Changed then and never seen for real: links and
  attachments opened on Windows (`rundll32 url.dll,FileProtocolHandler`),
  the store's passphrase in the Keychain and the Credential Manager (seen
  with gnome-keyring only), a notification's Reply in a running iPhone
  app, the iPhone's file protection.
- **Arch package** (`packaging/arch/PKGBUILD`): written, never built.
- Never seen against a real server: link previews, audio through `mpv`,
  the IServ poll-vote fix, the thread part of the unread fix, signing in
  through the browser from the accounts dialog, forwarding a file into a
  room of an account on another server (`forward::carry` reads the file
  through the account that showed it and uploads it to the other one's
  server; a file already on that server stays where it is), the refusal to
  forward an encrypted file into an unencrypted room. An update was
  installed for real on Linux (0.12.0 to 0.13.1, 2026-12-09: `/update`
  and `mothrix update`); on Windows, and the desktop GUI's, not yet.
- Notifications in kitty (OSC 99) were only tried in a pseudo-terminal
  that answered like kitty, not in kitty itself (its pictures were); inside tmux or screen
  they do not get through. Elsewhere a click on a notification does
  nothing (`notify-send` could report it with `--action --wait`).
- Not there: room addresses (aliases) and the public room directory,
  room upgrades, ignoring people, sharp pictures inside
  terminal multiplexers, a picture viewer inside the terminal, spaces more
  than one level deep, unread markers per thread.
- Verification with another person shows their request only when it
  decrypts on arrival; into a brand-new direct chat it can be missed.
