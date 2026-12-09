# The iPhone screens in nsh (spike)

The question this began with (as the branch `nsh-spike`): can the iPhone app get
a polished, native-feeling UI from [nsh](https://nsh.dev) (Native Shell,
longbridge/nsh: TSX screens drawn with UIKit, Android views, AppKit, GTK
4 …) while mothrix's Rust core stays as it is?

## How it is put together

- `ui/` is an nsh app in TSX: `App.tsx` (the navigation stack), and in
  `ui/src/` the room list, conversation, room info, search and settings.
  `protocol.ts` has Rust's events and what each does to the screens'
  state (`reduce`); `bridge.ts` keeps that state as signals and sends
  actions, through `platform.ts` (the Swift host; the desktop's engine
  is `desktop/engine.ts`). Questions whose answer comes later go through
  `bridge.ask` (a number the answer brings back; only the last of each
  kind is answered).
- The Swift app stays the host (`ios/App/NshHost.swift`): an
  `NshAppView` gets every event of Rust as the JSON Rust wrote
  (`NshBridge.forward`), and hands the screens' actions back
  (`host.post("act")`). The store, push, the notification and share
  extensions, the Keychain and pausing in the background are unchanged
  Swift. What the screens cannot do themselves is a host call:
  `pickPhoto`, `pickFile`, `pickAvatar`, `camera`, `voiceStart`,
  `voiceSend`, `voiceCancel`, `share`, `classic`.
- `ios/fetch-nsh.sh dev|release` fetches nsh 0.8.0 on the Mac (the CLI
  and the iOS SDK, checksums checked), copies one framework into
  `ios/build/` and builds `ui/` into the app (`build/nsh`). The iOS
  workflow runs it with `release`.
- In the app: Settings → "Classic screens" goes back to the SwiftUI ones,
  whose menu has "[new look (nsh)]".
- The core got two things for it: each room's newest message
  (`RoomEntry.latest`, from the SDK's latest events), and its picture
  (`RoomEntry.avatar`: the room's, in a direct chat the other person's),
  fetched when the app asks (`Command::RoomAvatar`, the server's
  thumbnail cut square, three at a time, not while paused). The app asks
  only while Settings → "Beside each chat" says Pictures (the `avatars`
  preference: pictures, initials or nothing). The accounts' own pictures
  come the same way (`Command::OwnAvatar`, which `Accounts::send` hands to
  every account; `Update::OwnAvatar`), kept under the user id. A new
  picture is `Action::SetAvatar` (PNG or JPEG, base64) for the account
  (`Command::SetOwnAvatar`) or a room (`Command::SetRoomAvatar`, offered
  where `RoomDetails::can_set_avatar`); the host's `pickAvatar` picks a
  photo and makes it a JPEG of at most 1024 points.

## Trying it

```sh
dev/server.sh                 # with MOTHRIX_DEV_BIND=<address> for the Mac
dev/sim.sh                    # build and start the app in the simulator
dev/nsh-sync.sh start         # nsh dev on the Mac, the app against it
dev/nsh-sync.sh               # after each change of ui/: it reloads in a second
python3 -I dev/seed-avatars.py target/dev/seed.json   # pictures for some rooms, amy and ben
```

The simulator does not reach a dev server on this machine (only the
Mac's own address), so `nsh dev` runs on the Mac and `ui/` is copied
there. `nsh check` in `ui/` type checks (no Node needed).

## What works (seen in the simulator, against the test server)

Room list (titled mothrix; sections with their subsections indented,
pictures or initials or nothing beside each room, newest message and
time, badges; long press: pin, read, low priority, move to an own
section; a bar at the bottom, in reach of the thumb: settings, the
unread filter, search, new chat or room, joining; with several accounts,
one account's rooms or all; an invitation asks to join or decline),
conversations (bubbles grouped by sender, Rust's styled text, code
blocks, replies, reactions (a long press on one, or "Who reacted" in a
message's menu, says who; "More reactions…" has every emoji, found by
name), "read by" under a message (unless read receipts are off), link
previews, polls with vote bars, who voted, and ending, pictures, files,
threads, the pinned messages, editing, deleting, forwarding, @-mentions
from the room's members; sending photos, a photo taken now, files, voice
messages and new polls), room info (notifications, rename, topic, the
room's picture, invite, members, leave), search in a room or everywhere,
a search hit or a reply's original scrolled to and marked, settings
(accounts: adding, signing out, your picture, verifying, key backup,
recovery key; accounts that did not start, and removing them; own
sections: also in the unread view, moving, renaming, removing; themes;
the switches), emoji verification as a sheet of its own, a welcome page
that signs in.

## What nsh 0.8 did that we worked around

- **List rows do not follow their item.** A recycled `List` cell kept
  showing an earlier message (reactions not showing, wrong order, missing
  messages once older ones came in), with function children and with
  `item()` read inside alike. The room list gives each row a key with
  what changes its look; the conversation is a plain `Scroll` (it holds a
  few hundred messages at most). Worth a small repro for nsh.
- **A percentage `max-width` in a list row** was measured narrower than
  it was drawn: rows overlapped. Widths in points (`windowSize()`) work.
- **A controlled `Input`** (`value` from a signal) lost keys typed fast;
  the box keeps its own text, and a ref empties or fills it.
- **Menus** cannot show the small horizontal row of emoji iOS uses for
  reactions: they are a vertical list.
- A page's `headerStyle` took away the large title of the room list.
- **SF Symbols** exist only for buttons in the system header. The room
  list's bottom bar draws its icons with a `Canvas` and SVG paths.
- **`Switch`** (like most of `nsh/base`) has no look of its own: without
  `trackClass` and `thumbClass` it is invisible but still takes taps.

## Open

- Not tried, for want of a way to in the simulator or the test server:
  the verification sheet, link previews (the test server makes none),
  accounts that did not start, a photo from the camera (the simulator's
  takes none), and renaming, moving or removing an own section (the
  simulator's list also holds a real account's sections).
- Pictures beside messages and members (the core fetches rooms' and
  accounts' own pictures only), and who is writing in the room list.
- Never run on a phone but through TestFlight builds of the branch; how
  nsh behaves while iOS suspends the app is not documented and not seen.
- The SwiftUI screens and the nsh ones both stay in the app; one of them
  would go before this could be merged.
