# Configuration

Most of it is in the settings dialog (`Alt+S`); this is what the file holds,
and what only the file can do: your own colours and keys.

mothrix writes the file itself whenever a setting, a section or a fold
changes, and writes it whole: comments and keys it does not know are not
kept. Keep notes about your settings somewhere else.

## Where mothrix keeps its files

| | Linux | macOS | Windows |
|---|---|---|---|
| Settings | `~/.config/mothrix/config.toml` | `~/Library/Application Support/mothrix/config.toml` | `%APPDATA%\mothrix\config.toml` |
| Accounts | `~/.local/share/mothrix/<profile>/` | `~/Library/Application Support/mothrix/<profile>/` | `%APPDATA%\mothrix\<profile>\` |
| Attachments you opened | `~/.cache/mothrix/media/` | `~/Library/Caches/mothrix/media/` | `%LOCALAPPDATA%\mothrix\media\` |

Each account's folder holds its session, encryption keys and log, and
only you can enter it; the same goes for the folder of opened attachments
(they lie there decrypted) and for the files with your settings,
drafts and reminders. Attachments you opened are deleted again after a day.

An account's store (its encryption keys and what it has read of its rooms)
is encrypted with a passphrase that mothrix makes at sign-in and keeps in
the system's keyring: the desktop's Secret Service on Linux (GNOME Keyring,
KWallet), the Keychain on macOS, the Credential Manager on Windows. A copy
of the files alone (a backup, a disk taken out) then does not give the
store away. The passphrase protects the store only. The account's
`session.json`, which holds the access token that signs it in, the
drafts, the log and the attachments you opened are plain files, protected
by their permissions alone: who can read a copy of them can read these.
Where no keyring can be
reached when signing in (no desktop session, over SSH), mothrix says so
and the store is protected by the file permissions only. An account
signed in that way, or with a version before this, stays as it is until
it signs out and in again. An account whose passphrase is in the keyring
can only be started where that keyring can be read.
Next to the accounts: `emoji.json` (the emoji you take most) and
`dictionaries/`; next to the settings: `words.txt` (words the spell check
ignores).

A `config.toml` with a mistake in it (a typing error, `"yes"` where `true`
is meant) is never written over: mothrix says what is wrong, leaves the
accounts out (the file may name a proxy it must not go around) and saves
no settings until the file is put right.

## The settings

`config.toml` holds what the settings dialog changes:

- `theme`, `sort`, `images = "auto"|"kitty"|"sixel"|"blocks"|"off"` (set
  `"blocks"` if pictures show up as odd characters, e.g. inside a terminal
  multiplexer)
- switches (`true`/`false`): `notifications`, `notification_text` (a
  desktop notification says who wrote and the message's first line;
  `false`: only the room), `spellcheck`, `room_events`,
  `mixed_list`, `spaces` (off by default), `typing_notices`, `read_receipts`,
  `read_receipts_count` (only how many have read a message, "✓ read by
  12 people", not their names), `link_previews`, `updates` (look for a new release daily; see
  [updates.md](updates.md))
- `long_messages` (lines before a message folds, `0` for never; the
  settings offer 8, 15 and 30, any other number written here stays)
- `room_list_width` (columns, 16 to 60; default 32), `info_panel`
  (`true`: the room info beside the conversation is open) and
  `info_panel_width` (columns, 30 to 80; default 44). A narrow terminal
  shows less of either: the conversation keeps 36 columns beside the
  room list and 40 beside the panel, which is otherwise not shown
- `unread_only` (`true`: the room list shows the unread view, as it was
  left with `U` or `Alt+U`)
- what the unread view lists besides what is unread, read or not:
  `unread_pinned` (`true`, the default: the pinned rooms) and `unread_sections`
  (names of your own sections, like `["Work", "Family/Kids"]`; a section
  brings its subsections). Kept on this device only, unlike the sections;
  `unread_linger` (seconds, `0` by default): how long a chat that was
  read stays among the unread ones after it is no longer the open one
- `spell_languages`, `languagetool_url`, `languagetool_languages`,
  `languagetool_username`, `languagetool_api_key` (the terminal and the
  desktop GUI; the iPhone app corrects as its keyboard is set and never
  asks a LanguageTool server)
- for the iPhone app and the desktop GUI only: `avatars` (what a room's
  row shows beside it: `"pictures"`, the default, its picture or the
  other person's, initials where there is none; `"initials"`; `"off"`)
  and `double_tap_reaction` (the emoji a double tap on a message reacts
  with on the iPhone; empty, the default: nothing); for the iPhone app
  only: `unread_from_bottom` (`true`: the unread view lists its chats
  from the bottom up, the first one just above the bar; the default
  `false`: from the top) and `next_unread_button` (`false`: no button
  to the next unread chat over a conversation's message box; the
  default `true`: offered)
- `proxy = "http://proxy:3128"` for networks without a direct way out:
  every connection goes through it (`https://` and `socks5://`,
  `socks5h://`, `socks4://` proxies work too; `socks://`, as some
  desktops write it into `all_proxy`, is read as `socks5://`). Without it the
  environment's, as other programs read them: `HTTPS_PROXY`,
  `HTTP_PROXY` (for `http://` addresses, a LanguageTool server for one)
  and `ALL_PROXY`, none of them for the hosts `NO_PROXY` names; else
  direct (automatic proxy discovery is not used). A proxy address that
  cannot be used stops mothrix from connecting rather than going around
  it. A password in it (`http://user:password@proxy:3128`) is not shown
  in the settings: the address is typed anew there (`Enter` on the
  empty field keeps it, `Delete` on the row takes it away)
- `account` (the profile the room list shows; empty for all),
  `account_order` (the accounts' order as profile names, as `K` and `J`
  in the accounts dialog leave it; those not named follow),
  `[account_names]` (your names for accounts), `iserv` (the profiles in
  IServ mode, like `["school"]`: only what IServ's messenger has is
  offered for them), `folded` (folded sections),
  `[[sections]]` (your sections; the accounts keep them too, and what they
  keep wins at the start)

## Your own colours

Write themes into `config.toml`, as many as you like:

```toml
theme = "goa"

[[themes]]
name = "goa"
base = "catppuccin"         # start from a built-in theme (default: mothrix)
accent = "#ff00aa"          # change what you want: fg, dim, accent, border,
unread = "#ffee00"          # selection_bg, selection_fg, unread, mention,
senders = ["#00ffcc", "#ffee00", "#ff00aa"]   # error, success; names of people
```

A theme's `background` is painted only by the iPhone app and the desktop
GUI; the terminal keeps its own.

The built-in themes are `mothrix`, `tokyo-night`, `catppuccin`,
`gruvbox`, `nord`, `everforest` and `rose-pine`. `Ctrl+T` goes through
them all, in the terminal and the desktop app alike: those another
program keeps (below) first, then the built-in ones, then yours. A theme
of yours needs a name of its own: one called like a built-in theme, or
like another of yours before it, is left out, and the status bar says so
at the start. One another program keeps under the name of one of yours
takes its place.

### Omarchy

On [Omarchy](https://omarchy.org) the theme `omarchy` is there too: the
colours of the theme Omarchy has set, read from its `colors.toml`
(`~/.local/state/omarchy/current/theme/`, or `~/.config/omarchy/current/theme/`
on Omarchy 3). When Omarchy sets another theme, mothrix changes with it
within two seconds, without a restart. It is the default where no theme
was chosen, and none chosen stays saved as `theme = ""`, so mothrix goes
on following whatever is there. If your config file already names a
theme (mothrix 0.14 and earlier saved the one shown even when none was
chosen), choose `omarchy` once: `Ctrl+T`, the settings (`Alt+S`, Theme)
or `/theme omarchy`.

### Themes another program writes

Every file in `~/.config/mothrix/themes/` is a theme named after the file
(`noctalia.toml` is the theme `noctalia`). It holds what a `[[themes]]`
entry does, without the name:

```toml
base = "nord"               # optional, as above
accent = "#d0bcff"
fg = "#e6e1e5"
senders = ["#d0bcff", "#ccc2dc", "#efb8c8"]
```

This is for a desktop's theming to write: mothrix changes its colours
within two seconds when the file is written again, without a restart.
Where no theme was chosen, mothrix starts with Omarchy's or else the
first of these. A file that cannot be read is named in the status bar;
the theme keeps the colours it had.

**Noctalia** writes `noctalia.toml` with the template in
[`packaging/noctalia/mothrix/`](../packaging/noctalia/mothrix/), in dark
or light as your apps run. Until it is among Noctalia's community
templates (Settings → Templates), add it as your own: copy `mothrix.toml`
from there to `~/.config/noctalia/templates/`, and add to Noctalia's
config (`~/.config/noctalia/config.toml`):

```toml
[theme.templates.user.mothrix]
input_path  = "$XDG_CONFIG_HOME/noctalia/templates/mothrix.toml"
output_path = "$XDG_CONFIG_HOME/mothrix/themes/noctalia.toml"
```

Then choose `noctalia` in mothrix once. The terminal's background is the
terminal's: Noctalia's template for your terminal (kitty, foot, Alacritty,
Ghostty) changes it. **matugen**, **wallust** or **pywal** can do the same
with a template of their own that writes a file there.

## Your own keys

Every key in the help's lists of keys that are not fixed can get other
keys, or none (the desktop GUI takes those that work everywhere from
here too, from its next start): in the settings (`Alt+S`, **Keys**: `Enter` and then the
new key, `+` adds one, `Backspace` leaves it without, `d` gives it its
built-in keys back), or here:

```toml
[keys]
search = "ctrl+s"          # Ctrl+S in place of Ctrl+F
reply = ["r", "R"]         # two keys
theme = ""                 # none: Ctrl+T does nothing now
pin_message = "P"          # a capital letter is a key of its own
```

A key you give one is that one's alone: the built-in key it replaces does
nothing any more (or is free for another), and a built-in key of another
that does something where this one works is taken from it (the keys
dialog says so; `find_room` has no key after `search = "ctrl+k"`). Where
they work apart, the same key does two things: `p` pins a room in the
room list and a message in the conversation.

The names, by where they work (the keys dialog lists them with what they
do):

- everywhere: `help`, `quit`, `find_room`, `search`, `settings`,
  `accounts`, `unread`, `emoji`, `format`, `room_info`, `theme`,
  `paste`, `previous_room`, `next_room`, `next_unread`, `switch_pane`,
  `scroll_up`, `scroll_down`, `bottom`, `border_left`, `border_right`
- in the room list: `filter`, `pin`, `low_priority`, `info`,
  `notifications`, `unread_view`, `sort`, `move_up`, `move_down`,
  `next_account`, `mix`, `to_section`, `sections`, `next_section`,
  `previous_section`, `fold`, `unfold_all`
- in the conversation: `newest`, `first_unread`, `to_message_box`
- on the selected message: `reply`, `react`, `edit`, `delete`, `open`,
  `copy`, `select_text`, `copy_code`, `expand`, `pin_message`, `forward`,
  `thread`, `edits`, `quoted`, `remind`, `vote`, `end_poll`

Keys are written like `ctrl+k`, `alt+up`, `alt+shift+left`, `f5`,
`pageup`, `tab`, `g`, `G` (or `shift+g`), `<`, `space`. One that works
everywhere needs Ctrl or Alt, or is an F key (or `Tab`, `PgUp`, `PgDn`),
so that typing stays possible, and is none that edits the text (`Ctrl+A`,
`Ctrl+E`, `Ctrl+U`, `Ctrl+W`, `Ctrl+H`, `Ctrl+V` but for `paste`,
`Ctrl+←` `→`, `Alt+←` `→`, `Alt+B`, `Alt+F`, `Alt+D`). These stay as they
are: `Ctrl+C` (quit), `Alt+Enter` (a new line), `Shift+Tab` (round the
other way), `?` (the help where nothing is typed), and in the room list
and the conversation the arrows, `j` `k`, `Enter`, `Esc`, and the digits
of the reaction row; in the room list also `Shift+↑` `↓` (move the room
up or down in its section). A mistake in these entries is named in the status
bar at the start.
