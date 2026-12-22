# mothrix on the iPhone

An iPhone app (iOS 26 or newer) on the same Rust core as the terminal
client, with the themes, made for the thumb. Its screens are the desktop
GUI's (`ui/`, made with [nsh](https://nsh.dev); see
[nsh-spike.md](nsh-spike.md)).

![the iPhone app's screens: room list and a conversation](screenshots/iphone-nsh.png)

It has the room list with sections, pins and several accounts;
conversations with Markdown, pictures, files, voice messages, replies,
reactions, threads and polls; search, room info, verification and key
backup; drafts per chat. Polls show who voted for what. Swipe a message to the left
to answer it, double tap to react, hold it for the menu and who reacted;
hold a room to pin it, mark it read, make it low priority or move it
into a section (its notifications, muted too, are in its info). Photos
from the camera, voice messages, and "mothrix" in other apps' share
sheet (it asks before sending to the room you tapped; files up to 40 MB,
which it reads whole: a larger one is sent from the chat). Push
notifications show who wrote what, decrypted on the phone; they can be
answered or marked read right there (an invitation's cannot: a tap on it
asks first), and go away once the app sees the room read, here or on
another device.

It is not in the App Store; testers get it through TestFlight.

## How it is put together

- **`crates/mothrix-ffi`** is mothrix-core for the app, through
  [UniFFI](https://mozilla.github.io/uniffi-rs/). What the app shows is
  kept in Rust (`view.rs`, tested on Linux); the nsh screens (`ui/`)
  draw it. Between them is JSON: the screens send actions
  (`Mothrix.act`), Rust sends events (`Listener.onEvent`), each
  `{"type": …}`, which the Swift host hands to the screens as they are
  (`NshHost.swift`) and of which it reads, with `Codable`, only what
  push, the icon's number and the share extension need.
- **`ios/`** is the app around them, built with
  [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`project.yml`):
  - `Mothrix`: the app;
  - `MothrixNSE`: the notification service extension, which fetches and
    decrypts the message a push is about;
  - `MothrixShare`: the share extension;
  - `MothrixTests`: decoding the JSON samples Rust writes
    (`MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi`).
- The app and its extensions share one store in the app group's folder.
  The SDK's cross-process locks keep them from writing at once; the
  extensions use short-lived clients of their own (`notification` and
  `share` in `mothrix-ffi`), one at a time in each process. A
  notification's action comes to the app's process (`respond`): the
  running accounts do it, and only when none run (iOS woke the app just
  for this) a short-lived client does. The accounts start only after
  such a client is done.
- In the background the app holds nothing of that store: iOS ends an app
  it suspends while it holds a lock on a file there (`0xdead10cc`, seen
  in TestFlight build 10). Going to the background, the app asks iOS for
  some seconds and calls `pause` (`mothrix-ffi`), which stops every
  account's sync and the timers that look into the store
  (`Command::Pause`), closes the stores once what is being written is
  written (the SDK's `Client::pause`: its own tasks go on writing after
  the sync stopped, which ended the app in TestFlight build 337), and
  returns once all have; back in the front, `focus(true)` opens them
  and starts the sync again. What an account is asked meanwhile waits
  for that, in order: a tapped notification opens its room before the
  app is told it is in front (build 348 showed "the store is closed").
  A notification's answer while paused opens its account's stores for
  itself, and the app pauses again after it.

## What is kept on the phone, and how

Everything is in the app group's folder, which the app and its two
extensions share. Its files can be read from the first unlock after the
phone started (the notification extension works while the phone is
locked); accounts and caches stay out of backups. An account's store is
encrypted with a passphrase the app makes once and keeps in the Keychain
(`Shared/StoreKey.swift`; the app group is its access group, so the
extensions read it too; it never leaves the device). Accounts signed in
before that have no passphrase until they sign out and in again. If the
Keychain gives no passphrase while an account signs in, its store is
made without one and the app says so; it stays that way until the
account signs out and in again. If the Keychain does not give the
passphrase out later, an account whose store has one does not start and
the app says why.

An account that did not start is listed with its reason in the menu and
on the sign-in screen, and can be removed from the phone there. It is
signed out on its server too (with its session's token alone when its
store does not open), so that its pusher stops; when the server cannot
be told, the app says so, and the session is to be removed from another
device. While the config file cannot be read (a mistake typed into it on
the desktop), no account starts and none is offered for removal: the
app says what is wrong with the file, runs with the defaults and saves
no settings until it is put right.

An attachment of a kind that is not opened (a web page, a program) is
saved, and its message then offers `[share …]`: the share sheet passes it
on to Files or another app.

## How a notification gets to the phone

1. The app gets an APNs device token and registers a pusher for it with
   each account's homeserver (`mothrix_core::push`): the push gateway,
   `format: event_id_only`, and a payload with `mutable-content`.
2. The homeserver sends each message that should notify to the gateway:
   room id, event id, unread count, **no text**.
3. The gateway ([Sygnal](https://github.com/matrix-org/sygnal)) hands it to
   Apple with the app's key.
4. On the phone the notification extension opens the shared store,
   fetches and decrypts the event, and shows sender and text (within the
   extension's limits of about 24 MB and 30 seconds; otherwise "New
   message" stays). Every push opens the store anew. "Reply" and "Mark
   as read" on the notification are done by the app's process: by its
   running accounts, or by a short-lived client when the app does not
   run. An invitation's notification offers neither.

The TestFlight builds use the gateway `https://push.tmrk.de` with the app
ids `de.tmrk.mothrix` (APNs production) and `de.tmrk.mothrix.dev` (APNs
sandbox, for builds from Xcode).

## Building it

On a Mac with Xcode 26, Rust with the iOS targets, and XcodeGen:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
ios/build-rust.sh                # MothrixFFI.xcframework (a dynamic framework) and the Swift bindings
cd ios && xcodegen               # Mothrix.xcodeproj
open Mothrix.xcodeproj
```

The Rust side is one dynamic framework, `MothrixFFI.framework`, in the
app's `Frameworks` folder; the notification and share extensions load it
from there (`@executable_path/../../Frameworks`). Linked statically, the
app and each extension carried a copy of their own.

`ONLY_SIMULATOR=1 ios/build-rust.sh` builds for the simulator only, which
is quicker.

### Under your own name

The bundle ids, the app group and the push gateway are mothrix's own. For
builds of yours, change them everywhere they appear:

```sh
grep -rln 'de\.tmrk\.mothrix\|push\.tmrk\.de' ios/ crates/ dev/
```

(`ios/project.yml`, `ios/App/Store.swift`, the two extensions, and a
test in `mothrix-ffi`.) Then, in Apple's developer portal:

- an App Group, say `group.org.example.mothrix`;
- App IDs for the app (Push Notifications and App Groups), and for
  `.nse` and `.share` (App Groups only), each with the group;
- the app in App Store Connect, for TestFlight;
- an APNs key, for your own Sygnal with an app entry per app id
  (`topic` = the app's bundle id, `platform` production or sandbox).

Each App ID has to be made by hand: signing at export does not register
new ones ("No profiles for …").

## CI and TestFlight

`.forgejo/workflows/ios.yml` builds and tests on a Mac runner (label
`macos`) for every push that touches the code; started by hand with
"testflight" on, it uploads to TestFlight instead. It needs these
secrets: `APPLE_TEAM_ID`, `ASC_KEY_ID`, `ASC_ISSUER_ID`, `ASC_KEY_P8` (the text of an
App Store Connect API key's file, with the Admin role), `CI_KEYCHAIN_PASSWORD`.

After the upload, `ios/testflight.py` waits until Apple has processed the
build, writes its "What to Test" (the subjects of the commits that touch
the app since the build before; a release's commit is its `CHANGELOG.md`
section) and asks for beta review. Once Apple approved it (minutes,
mostly; until then App Store Connect refuses it with a 404 about the
build), it adds it to the external group "void" (there is an internal
"void" too, which gets every build by itself). Started by hand with
"hand_out", the workflow does only this, for the newest build.
The testers get no mail or push about a build (the script switches the
build's "notify testers" off before it hands it out; it is in their
TestFlight app all the same). With `NOTIFY_TESTERS=true` in the step's
environment they are told as Apple does.
Each build's notes end with "Built from" and its commit: that is where
the next build's notes start (before there is one, after the last release
tag).

Cargo's target folder stays on the Mac between runs (`~/ci-target/mothrix`,
started over past 40 GB), so a run rebuilds only what changed. The Mac
has to be on power: on battery it sleeps in the middle of a job, and the
job crawls along in its short wakes.

How signing works there, and why:

- A runner that runs as a background service (no one logged in) cannot
  sign with a key from a keychain: `codesign` fails with
  `errSecInternalComponent`, however the keychain is set up.
- So the archive is built unsigned, signed ad hoc with the targets'
  entitlements, and `xcodebuild -exportArchive` signs it with Apple's
  cloud-managed distribution certificate and uploads it. That needs the
  API key's Admin role ("Cloud signing permission error" otherwise).
- App Store Connect wants the app iPhone only or with every orientation:
  `TARGETED_DEVICE_FAMILY: "1"` per target, portrait,
  `UIRequiresFullScreen`.
- The build number is the run number (`CURRENT_PROJECT_VERSION`);
  `testflight.py` finds the build by when it was uploaded all the same.
  The version App Store Connect sees is always 1.0 (`project.yml`): Apple
  reviews the first build of every new version before external testers
  get it (hours, up to a day; 0.17.3 waited so, 2026-12-11), and later
  builds of a version it passed in minutes. mothrix's version is the
  workspace's (`Cargo.toml`): Settings, About shows it (Rust's, with the
  commit for a build that is not a release, and the build number), and
  each build's "What to Test" starts with it.

## Trying it in the simulator

From a Linux machine, the `dev/` scripts drive a Mac over SSH. Put where
it is into `dev/local.env` (from `dev/local.env.example`), then:

```sh
MOTHRIX_DEV_BIND=<this machine's address> dev/server.sh   # the test server, reachable from the Mac
dev/sim.sh                       # build the committed tree, install, start
dev/sim-shot.sh rooms            # → target/dev/sim/rooms-small.png
dev/mac.sh 'axe tap --label "Lunch Club" --udid …'        # AXe drives the simulator
dev/mac.sh 'axe describe-ui --udid …'                     # what is on screen
```

Sign in there to `http://<this machine's address>:16167` as `tester` /
`pw-tester-12345`. The simulator build is signed ad hoc with the
entitlements, so the app group and the share extension work. Real push
needs a signed build on a phone; `xcrun simctl push` shows a notification
(put `mothrix_room` and `aps.category: message` into the payload, since
the notification extension does not run for it), and its actions work.

Every build logs, to `mothrix-app.log` (and `mothrix-nse.log`, …), the
SDK's warnings, when the app comes to the front, goes to the background
and is paused, and any panic with where it happened; "Send log" under
Settings, About hands the last part of each over. The Rust code keeps its names
and line numbers in a dSYM of its own (`build-rust.sh` makes it, and the
xcframework hands it to the archive),
so a crash report from TestFlight or the phone's Analytics Data names
them: Xcode's Organizer does that with the dSYM uploaded to App Store
Connect, or by hand on the Mac with `xcrun atos` and the archive's
dSYM, whose UUID is the report's `slice_uuid`. The CI keeps each
TestFlight build's dSYMs on the Mac for 100 days, in
`~/ci-dsyms/DATE-runN-COMMIT.tar.gz`.

Debug builds show a line with the item count in conversations and say
when an event or a message could not be read. They log each action's
kind (not what it holds: a password or a file can be in it) and each
event's first 120 characters to `mothrix-app.log`, and keep the last
event of each kind but a recovery key whole in `debug/` (both in the
app's folder).

## State

Seen working on a phone: push notifications with the decrypted text,
through TestFlight. In the simulator, against a test server and a school's
Synapse (IServ): everything the first paragraph lists, but for what follows.

Not seen yet: taking a photo (the simulator has no camera), recording
with a real microphone, a count-only push (Synapse sends one when
something was read elsewhere; the extension then only sets the number),
the share extension's 120 MB limit with a big upload (files over 40 MB
are refused, `matrix::SHARED_FILE_LIMIT`, only run in the tests), link previews.
Written without a Mac at hand and seen by no one yet (round two of the
second audit): `[share …]` for a saved attachment, a refused message's
text coming back into the message box or its conversation's draft, the
removal of an account whose store does not open signing it out on the
server, the time limit of a notification's Reply (25 s). Nor of the
review of #118: a recording still running stopped when the next one
starts, a file from the file picker read away from the main thread, and
the share sheet's `[cancel]` off while it sends.

Known gaps:

- Playing audio is iOS's viewer, with the formats it knows (the Ogg/Opus
  voice messages of other clients are untried).
- A notification goes when the app sees its room's count fall to
  nothing. For a message that came and was read on another device while
  the app did not run it never sees that: the notification stays until
  the room is opened or the notification is swiped away.
- A reminder ("Remind me…" in a message's menu, "Reminders" on the
  search page) is said by the app while it is in front, and by iOS at
  its time otherwise: Rust tells the reminders still to come (the event
  `reminder_alarms`, at most 32, none where the "notifications" switch
  is off), and the app hands each to iOS as a notification of its own
  (`App/Alarms.swift`: "Reminder: <room>", and who wrote the message
  and what, as the reminder keeps it, else "A message in <room>."; no
  server and no push has a part in it). Its time is picked on iOS's
  wheels (`App/DateTimeSheet.swift`, the host call `pickDateTime`),
  which "Remind me…" and "Another time" open at once (`askWhen` in
  `ui/src/Reminders.tsx`): the page of offered times and the calendar
  are the desktop's. One that was dismissed or put to another
  time is taken back or scheduled anew, the next time the app runs at
  the latest. A tap opens the message, as from the list of reminders.
  iOS has to allow the app's notifications. Seen in the simulator: the
  wheels and their pick in the field, the notification at its time with
  the app in the background, with the message's words, and the room
  opening from it. Not seen: the app ended by iOS before the time, a
  tap that starts the app, a phone; nor the wheels opening straight
  from a message's menu (2026-12-16, written while the Mac slept: the
  host presents them once the menu is gone, `NshHost.present`).
- Not there: signing in through the browser (SSO), the iPad.

The conversation is drawn upside down with each message turned back, so
that the newest message is where the list starts: SwiftUI's scroll
anchors lost short threads out of sight.
