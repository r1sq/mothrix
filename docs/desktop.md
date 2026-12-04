# The desktop GUI (Linux, Windows)

Branch `desktop-gui`, on homelab only, on top of `nsh-spike`. The terminal
client stays as it is; this is a second way to use the same accounts.

## How it is put together

- `desktop/` is an nsh app: `App.tsx` lays the iPhone's screens
  (`ui/src`) out in one window, the room list on the left and on the
  right what is open (a conversation, a thread, room info, settings,
  search), each page with a header of its own (`ui/src/Page.tsx`: on
  the iPhone the system draws it, on the desktops nsh draws none). Menus
  open with a right click (`ui/src/Menu.tsx`: the system's menu on the
  iPhone, drawn items on the desktops). Enter sends, Shift+Enter is a new
  line.
- The accounts run in `mothrix-engine` (`crates/mothrix-gui`), which the
  window starts as its child (`nsh.json` grants running it, by name, so
  it is found on `PATH`, and passes it the desktop's environment:
  `XDG_*`, D-Bus, the display, proxies). Actions go to its stdin, events
  come back on stdout, both as JSON lines, the same JSON as the iPhone
  app's (`mothrix-ffi`'s `view.rs`); a long event comes in pieces
  (`+…` lines, then `=…`). It ends when the window closes (stdin ends).
- `Mothrix::desktop` (`mothrix-ffi`) starts the core the terminal's way:
  its folders, config, keyring and account locks. So the GUI and the
  terminal client share accounts and settings, but not at the same time
  for one account (the second one leaves it out, as two terminals do).
- Files and pictures to send, and new pictures for an account or a room,
  are picked with the system's file dialog, which the engine opens
  (`rfd`, through the desktop portal on Linux) and sends by path
  (`upload_path`, `set_avatar` with `path`).
- Not on the desktop (yet): the camera, voice messages, the classic
  screens, notifications on the desktop.

## Trying it

On a desktop with nsh (and GTK 4 on Linux):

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

The room list with pictures and sections, opening a room, its messages,
polls and reactions, sending with Enter, the message menu (right click)
and reacting from it, the "+" sheet, room info, settings, search, going
back.

## Open

- Never run on a real desktop: GTK on Wayland or X with a window
  manager, Windows at all (nsh's Win32 runner, and whether it finds
  `mothrix-engine` beside it), the file dialog (no portal in docker).
- A package: `nsh package --target linux|windows` makes the runner and
  the screens, but takes no files of ours; `mothrix-engine` has to go
  beside it (Windows) or on `PATH` (a `.deb` into `/usr/bin`).
- nsh's own sheets (the "+" and confirmation dialogs) are drawn light,
  not in the theme.
