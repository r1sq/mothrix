# The iPhone screens in nsh (spike)

Branch `nsh-spike`, on homelab only. The question: can the iPhone app get
a polished, native-feeling UI from [nsh](https://nsh.dev) (Native Shell,
longbridge/nsh: TSX screens drawn with UIKit, Android views, AppKit, GTK
4 …) while mothrix's Rust core stays as it is?

## How it is put together

- `ui/` is an nsh app in TSX: `App.tsx` (the navigation stack), and in
  `ui/src/` the room list, conversation, room info, search and settings.
  `bridge.ts` keeps what Rust's events say as signals and sends actions.
- The Swift app stays the host (`ios/App/NshHost.swift`): an
  `NshAppView` gets every event of Rust as the JSON Rust wrote
  (`NshBridge.forward`), and hands the screens' actions back
  (`host.post("act")`). The store, push, the notification and share
  extensions, the Keychain and pausing in the background are unchanged
  Swift. What the screens cannot do themselves is a host call:
  `pickPhoto`, `pickFile`, `share`, `classic`.
- `ios/fetch-nsh.sh dev|release` fetches nsh 0.8.0 on the Mac (the CLI
  and the iOS SDK, checksums checked), copies one framework into
  `ios/build/` and builds `ui/` into the app (`build/nsh`). The iOS
  workflow runs it with `release`.
- In the app: Settings → "Classic screens" goes back to the SwiftUI ones,
  whose menu has "[new look (nsh)]".
- The core got one thing for it: each room's newest message
  (`RoomEntry.latest`, from the SDK's latest events).

## Trying it

```sh
dev/server.sh                 # with MOTHRIX_DEV_BIND=<address> for the Mac
dev/sim.sh                    # build and start the app in the simulator
dev/nsh-sync.sh start         # nsh dev on the Mac, the app against it
dev/nsh-sync.sh               # after each change of ui/: it reloads in a second
```

The simulator does not reach a dev server on this machine (only the
Mac's own address), so `nsh dev` runs on the Mac and `ui/` is copied
there. `nsh check` in `ui/` type checks (no Node needed).

## What works (seen in the simulator, against the test server)

Room list (sections, avatars, newest message and time, badges, long
press: pin, read, low priority; search, new chat or room, joining, the
unread filter), conversations (bubbles grouped by sender, Rust's styled
text, code blocks, replies, reactions, polls with vote bars and ending,
pictures, files, threads, the pinned messages, editing, deleting,
sending photos and files), room info (notifications, rename, topic,
invite, members, leave), search in a room or everywhere, settings
(accounts: adding, signing out, verifying, key backup, recovery key;
themes; the switches), a welcome page that signs in.

Verification is still the SwiftUI sheet, over the nsh screens.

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

## Open

- Never run on a phone but through TestFlight builds of the branch; how
  nsh behaves while iOS suspends the app is not documented and not seen.
- Jumping to a message (a search hit, a reply's original) opens its room
  but does not scroll to it: the `Scroll` keeps no row positions.
- Voice messages, the camera, link previews, typing indicators in the
  list, and sending into a thread from the room's menu are SwiftUI only.
- The SwiftUI screens and the nsh ones both stay in the app; one of them
  would go before this could be merged.
