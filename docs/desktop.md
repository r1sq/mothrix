# The desktop GUI (Linux, Windows)

Built on the iPhone's nsh screens ([nsh-spike.md](nsh-spike.md)). The
terminal client stays as it is; this is a second way to use the same
accounts. Releases carry it for Linux and Windows
(`mothrix-gui-VERSION-x86_64-linux`, `mothrix-gui-VERSION-x86_64-windows.exe`;
0.5.1 to 0.9.0 for Linux only, 0.9.1 to 0.11.0 not at all), and it
updates itself (Settings, Update; [updates.md](updates.md)).

![the desktop GUI: the room list beside a conversation](screenshots/desktop.png)

## How it is put together

- `desktop/` is an nsh app: `App.tsx` lays the iPhone's screens
  (`ui/src`) out in one window, the room list on the left and on the
  right what is open (a conversation, a thread, room info, settings,
  search), each page with a header of its own (`ui/src/Page.tsx`: on
  the iPhone the system draws it, on the desktops nsh draws none). Menus
  open with a right click (`ui/src/Menu.tsx`: the system's menu on the
  iPhone, but a message's is a sheet drawn there; drawn items on the
  desktops); a message's menu, like the rest
  of its row, is `ui/src/rows.ts`'s, tested in `ui/rows.test.tsx`. Enter
  sends, Shift+Enter is a new line.
- What the two shells do alike is in `ui/src/Shell.tsx`: the pages
  follow what Rust opened and going back tells Rust (the rule itself is
  `ui/src/routes.ts`, tested in `ui/routes.test.tsx`), the pages above
  the first one, the notice (gone after six seconds or at a press; the
  one that the engine ended stays), and the settings coming up when a
  new recovery key is there. `desktop/App.tsx` and `ui/App.tsx` keep
  their layout.
- The accounts run in the engine (`crates/mothrix-gui`), which the
  window starts as its child, as `mothrix-engine` (`nsh.json` grants running it, by name, so
  it is found on `PATH`, and passes it the desktop's environment:
  `XDG_*`, D-Bus, the display, proxies). Actions go to its stdin, events
  come back on stdout, both as JSON lines, the same JSON as the iPhone
  app's (`mothrix-ffi`'s `view.rs`); a long event comes in pieces
  (`+…` lines, then `=…`). The engine's own lines (`refresh`, `focus`,
  `clicked`, `pick` in; `notice`, `raise` out) are read and
  written in `crates/mothrix-gui/src/lines.rs`; the window's side is
  `desktop/engine.ts`, the screens' transport there. It ends when the
  window closes (stdin ends).
- `Mothrix::desktop` (`mothrix-ffi`) starts the core the terminal's way:
  its folders, config, keyring and account locks. So the GUI and the
  terminal client share accounts and settings, but not at the same time
  for one account (the second one leaves it out, as two terminals do).
- Files and pictures to send, and new pictures for an account or a room,
  are picked with the system's file dialog, which the engine opens
  (`rfd`, through the desktop portal on Linux) and sends by path
  (`upload_path`, `set_avatar` with `path`).
- Notifications: the View decides as everywhere (a room with news that
  is not the one being read; `focus true|false` from the window) and
  says what they say (the room's name; who wrote and the newest message,
  or only that there is one: `ClientState::set_rooms`). On Linux
  the engine shows them through the desktop's notification service
  (the View's `notify` event never reaches the screens there) and hears
  the click itself: it opens
  the room and asks the screens to bring the window forward (`raise`).
  With nsh's own notifications a click activated the GTK app, and nsh's
  host then opened an empty window of its own (one the app cannot see or
  close). On Wayland the click's activation token goes to the engine,
  so the GUI's window cannot come forward by itself; under niri the engine
  focuses it through niri's IPC (`$NIRI_SOCKET`: the window whose pid is
  its parent's, nsh's runner). Elsewhere nsh's `Notifications`, a press reported as `clicked
  <room>`.
- Shortcuts (`desktop/Shortcuts.tsx`): the terminal's keys that work
  everywhere which the screens have something for, with the keys the
  config's `[keys]` gives them. The engine resolves them as the terminal
  does (`mothrix_core::keys::resolve`) and sends them with the settings
  (`shortcuts`); the window binds them in nsh's app-wide keymap, before
  the focused message box and in text fields too, as in the terminal.
  This needs `"application": true` in `nsh.json`. Ctrl+K opens a page
  that finds a room by name (`FindRoom` in `ui/src/Search.tsx`), with
  what Rust finds for what is typed (`find_room`,
  `ClientState::find_rooms`: the terminal's filter, in the room list's
  order); Enter opens the first. The
  room above or below (`open_neighbour`) is Rust's to find
  (`ClientState::neighbour`): round at the ends, never an invitation,
  which a second open would join.
- Not on the desktop (yet): the camera, voice messages, the classic
  screens.

- `mothrix-gui` is one program: built by `dev/gui-build.sh`, it carries
  nsh's runner and the screens (`nsh package --target linux` of
  `desktop/`, or `--target windows`, packed in by its `build.rs`).
  Started, it unpacks them once per build into
  `~/.cache/mothrix/gui/<build>/` (the copies of other builds go), puts a
  link to itself there as `mothrix-engine` (on Windows a copy,
  `mothrix-engine.exe`), and runs the runner with that folder first on
  its `PATH` and its own path in `MOTHRIX_GUI_EXE` (what an update
  replaces); started under that name, it is the engine. A build without
  them (`cargo build`) is the engine alone.
- Updates (`crates/mothrix-gui/src/updates.rs`) run in the engine, as
  the terminal client's do (core's watcher, `mothrix_core::update::watch`,
  with `Program::Gui`): it tells the screens `{"type": "release", …}`
  with what to say now in `say` (`ui/src/protocol.ts`, `release`, shows it
  as it is), and installs on `{"type": "update"}`.

## Building it

```sh
dev/gui-build.sh          # target/release/mothrix-gui, one file (about 120 MB)
dev/gui-build.sh windows  # target/x86_64-pc-windows-gnu/release/mothrix-gui.exe (MinGW)
```

`dev/fetch-nsh.sh` fetches the nsh it is made with (Linux x86_64, checked
against a sha256 written there) and prints the folder to put on `PATH`;
`dev/fetch-nsh.sh windows` also nsh's Windows runner, so that the Windows
GUI is packaged on Linux. The release workflow on GitHub builds both the
same way (jobs `linux-gui`, `windows-gui`).

It runs where GTK 4 and WebKitGTK 6 are installed (Debian, Ubuntu:
`libgtk-4-1 libwebkitgtk-6.0-4`; Arch: `gtk4 webkitgtk-6.0`); nsh is only
needed to build it.

## Trying it

On a desktop with nsh (and GTK 4 on Linux), reloading as the screens change:

```sh
dev/gui.sh            # or: dev/gui.sh windows
```

Without a screen or GTK (this development machine), in docker against
the test server, with screenshots into `target/dev/shots`:

```sh
cargo build -p mothrix-gui
dev/gui-shot.sh wait:25 shot:list click:200,395 wait:6 shot:room
```

## Seen working (in docker, GTK, against the test server)

A notification of a new message (with dunst), the room list with pictures and sections, opening a room, its messages,
polls and reactions, sending with Enter, the message menu (right click)
and reacting from it, the "+" sheet, room info, settings, search, going
back. Then: folding long messages, the format sheet, earlier versions,
select text, spelling with a Hunspell dictionary (underlined in the box,
the bar above it, a correction), the message box as a rich editor
(`ui/src/MessageBox.tsx`, over `ui/src/composer.ts`: Enter sends, Shift+Enter, a mention, Bold,
an emoji, editing), a theme file followed while running, a text question
(the dialog drawn by the screens, `ui/src/Ask.tsx`: GTK's alert has no
text field), the new settings rows. Then: the shortcuts (Ctrl+K and a
room found by name, `alt+s` given to search in `[keys]`, F2, Alt+M,
Alt+E and Alt+↑ ↓ from the message box, Ctrl+T, their list in the
settings), the account's push targets listed and one stopped, the
identity reset with the password (a masked field) and the new recovery
key shown.

## Open

- Never run on a real desktop: GTK on Wayland or X with a window
  manager, Windows at all (nsh's Win32 runner, and whether it finds
  `mothrix-engine` beside it), the file dialog (no portal in docker).
- Windows: built (cross-compiled, packaged on Linux) but never run:
  whether nsh's Win32 runner finds `mothrix-engine.exe` on the `PATH` it
  was given, notifications (nsh's own there), the file dialog.
- An update installed for real (needs two releases with the GUI).
- nsh's own sheets (the "+" and confirmation dialogs) are drawn light,
  not in the theme.
