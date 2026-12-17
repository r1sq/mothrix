# Using mothrix

How to get around: keys, commands, several accounts, spell checking. What
there is to find is in [features.md](features.md); the config file in
[configuration.md](configuration.md).

## Keys

| Key | Action |
|-----|--------|
| `Alt+H`, `?` or `/help` | every key and command, narrowed by what you type (`?` not while typing) |
| `Tab` | switch between the room list, the message box and the room info beside the conversation (`Shift+Tab` the other way) |
| `Ctrl+K` or `/` | find a room by name, among all chats (also in the unread view or with one account shown) |
| `Ctrl+F` | search messages |
| `Ctrl+V` or `Shift+Insert` | paste a picture or text from the clipboard |
| `Alt+S` | settings |
| `Alt+A` | with several accounts: all of them, or one at a time |
| `Alt+U` | only unread chats, or all |
| `Alt+E` | emoji picker: search and pick an emoji for the message box |
| `Alt+M` | format menu (Markdown): bold, italic, strikethrough, code, code block, heading, quote, lists, link, for the word or line at the cursor |
| `Alt+I` | the open room's info beside the conversation, or not (a dialog where the terminal is too narrow for it) |
| `Alt+Shift+←` `→` | move the room list's border; while the room info beside the conversation has the keys, its border |
| `Alt+↑` `Alt+↓` | previous / next room (invitations are passed over) |
| `Alt+N` | the next unread chat after the open one, of whatever account; while catching up (`/catchup`), the next chat of that pass |
| `PgUp` `PgDn` | scroll the conversation |
| `Ctrl+End` | to the newest message (a click on `↓ jump to newest` too) |
| `Ctrl+T` | next theme |
| `Ctrl+Q` or `Ctrl+C` | quit |

`F1` to `F6`, the keys of earlier versions, still do what `Alt+H`, `Alt+S`,
`Alt+A`, `Alt+U`, `Alt+E` and `Alt+M` do.

These are the built-in keys. Any of them, and the letters below (but for
moving, `Enter` and `Esc`), can get other keys or none: settings
(`Alt+S`), **Keys**. The help (`Alt+H`) and the status bar show the keys
as you set them.

**In the room list:** `↑` `↓` / `j` `k` move, `Enter` opens, `p` pins or
unpins, `l` toggles low priority, `i` shows the room's info, `M` changes
its notifications, `s` changes the sort order (recent, name, unread
first, your own order), `<` and `>` (or `Shift+↑` `↓`) move the room up or
down among the rooms of its section (your own sections only; the first
press turns your own order on), `U` lists only unread
chats (or all again), `a` goes through the
accounts, `m` mixes rooms and people into one list, `g` chooses its
section, `G` manages the sections (`u` there: the unread view lists the
section too, read or not; `d` removes one, and asks first when chats or
subsections go with it: `d` again or `y` is yes), `z` folds the current section and leaves the
cursor on its header, where `z` or `Enter` unfolds it again, `J` and `K`
go to the next and the previous section's header, `Z` unfolds all. In
the unread view `z` folds the sections it keeps, apart from the list of
all chats.

**In the conversation:** `↑` from the message box selects the newest
message, `↑` `↓` move the selection, then `r` (or `Enter`) reply, `a` react (then
`1`-`9` for your favourites, `0` for all emoji), `e` edit, `c` copy, `p`
pin, `f` forward, `u` first new message, `t` open its thread (or start
one), `y` copy code, `x` unfold or fold a long message and the names of
who reacted or read it, `d` delete, `o` open attachment, `h` the earlier
versions of an edited message, `g` the message a reply answers (a click
on its quote too), `m` remind me of it (then the time: `↑` `↓` and
`Enter`, or its number; the last row takes a typed one), `b` vote in a poll (then `1`-`9` its
answers; in a poll of several answers each one is ticked or unticked,
`Esc` when done), `E` end your own poll, `Esc` back. `G` or `End` goes
back to the newest, with nothing selected, and `i` back to the message
box.

**Beside the conversation** (`Alt+I`, or a click on the room's name
above it): the open room's info, changing with the room you open, and its
settings as a second page (`s`, `Esc` back). Its keys are those of the
room info below; `Tab` gives it the keys and `Esc` gives them back, and
`/info` or `i` on the open room open it where the terminal is wide
enough. It stays open across restarts until `Alt+I` closes it. Drag the
border of the room list or of this panel with the mouse to make it wider
or narrower, or press `Alt+Shift+←` `→`; the widths are kept (settings:
**Room list width**, **Room info beside**).

**In the room info** (`i` on a room, `/info`): `↑` `↓` choose a person,
`m` a direct chat with them, `v` verify them, `i` invite someone, `x`
remove and `b` ban (where you may), `u` let someone banned back (they are
at the end of the list), `r` their role (`←` `→` choose member, moderator
or admin, `Enter` sets it; giving someone your own level cannot be taken
back), `n` and `t` the room's name and topic, `L` leave, `Esc` or `q`
closes it. `s` opens the
room's settings: who may join, who can read the history, encryption, and
which role may do what; `↑` `↓` choose a row, `←` `→` its value, `Enter`
sets it, `Esc` leaves it as it was. Turning encryption on asks first, as
it cannot be turned off.

**Copying part of a message:** `v` on the selected message shows its
text with a cursor. The arrows move it (`Ctrl` by words; `h` `l` `j` `k`,
`w` `b`, `Home` `End` and `0` `$` too), `Shift` with them marks (or `v`
once, then move; `a` marks all), and `Enter` (or `y`, `c`) copies what is
marked, or the word at the cursor when nothing is. With the mouse, drag over the conversation: what you pass
over is marked and copied when you let go; a double-click on a word of a
message copies that word. (`Shift` with the mouse still makes the
terminal's own selection, across the whole window.)

**While typing:** `Alt+Enter` starts a new line (`Shift+Enter` too, in
terminals that tell it from `Enter`). `@name` opens the member
suggestions (`↑` `↓` choose, `Tab` or `Enter` completes, `Esc` closes);
`:name` does the same for emoji. Clicking into the text places the cursor.
`Home` and `End` (`Ctrl+A`, `Ctrl+E`) go to the start and the end of the
line, `Ctrl+←` `→` move by words, `Ctrl+Backspace` (`Ctrl+H`) and
`Ctrl+Delete` delete one (`Alt` with them too, and `Alt+B`, `Alt+F`,
`Alt+D`; a word is letters and digits, or a run of other marks such as
`://`); `Ctrl+W` deletes back to the last space, `Ctrl+U` all of it. The
same keys work in every text field, and an `Alt` or `Ctrl` key that does
nothing types nothing.
`Alt+M` or the `+ format` button opens the format menu: a letter (`b` bold,
`i` italic, `s` strikethrough, `c` code, `k` code block, `h` heading, `q`
quote, `l` list, `n` numbered list, `u` link) formats the word at the
cursor, or the start of its line; doing it again takes it away. Messages
are sent as Markdown, so typing the marks yourself works the same.

**With the mouse**, a double-click on a file or picture opens it (as `o`),
and on a word of a text message copies the word.

**In the emoji picker** (`Alt+E`, the `+ emoji` button, or `0` on the
reaction row): type to search by name (`heart`, `party`, `tada`; several
words in any order, `heart red`), arrows
move, `PgUp` `PgDn` `Home` `End` jump, `Enter` or a click picks, `Esc`
closes.

Every key in the table, and the letters of the room list, the conversation
and the selected message, can get keys of your choice instead, or none:
in the settings (**Keys**) or in the config file, see
[configuration.md](configuration.md#your-own-keys).

## Commands

Typing `/` in the message box lists the commands; `Tab` completes one,
`Enter` completes it and runs it if it needs nothing more.

| Command | |
|---|---|
| `/me <action>` | an emote |
| `/poll Question \| Answer 1 \| Answer 2 [--multi] [--hidden]` | a poll |
| `/file <path> [\| caption]` (or `/upload`), `/paste` | send a file, the clipboard's picture |
| `/search [words]` | search messages |
| `/drafts` | where something is written and not sent |
| `/polls` | the open polls you have not voted in, among what this device has loaded |
| `/reminders` | the messages you asked to be reminded of, the due ones first |
| `/catchup [account or section]`, `/catchup skip`, `/catchup stop` | go once through the unread chats of one account or one of your sections |
| `/info`, `/pins` | the room's info, its pinned messages |
| `/invite <who>`, `/dm <who>`, `/room <name>`, `/join <#room:server>`, `/leave` | rooms and people |
| `/verify [who]`, `/recover <key>`, `/backup [new]`, `/reset-identity` | encryption |
| `/update` | install a new release of mothrix ([updates.md](updates.md)) |
| `/settings`, `/accounts`, `/theme <name>`, `/stop`, `/quit` (or `/q`) | the rest |

`/catchup` is for finishing one batch of unread chats, the school's
before the private ones, without a busy room pulling you back. It takes
the chats that are unread right now in the account or own section named
(its subsections with it; the open room's account with no name), in the
room list's order, and opens the first. `Alt+N` (or `/catchup` alone)
then goes to the next one of that list, which stays as it was: what
comes in meanwhile is not added, and a chat you have been to is not gone
to again, whatever arrives there. A chat read elsewhere meanwhile, or
gone, is passed over. The status line says how far the pass is and which
chat is next ("School: 3 of 12 · Alt+N next: Maths"); `/catchup skip`
passes that next chat by without opening it, so it stays unread.
After the last one, `Alt+N` ends the pass and says how many chats there
got something new meanwhile; `/catchup` then goes through those (the
skipped ones are left out), and `/catchup stop` ends a pass early or
puts that offer away. A name is an account's label or profile, or a
section's name (`School/Maths`, or `Maths` where only one is called
so); one that is both an account and a section is refused. A pass is not
kept over a restart.

`/drafts` lists the rooms and threads that have a draft: the room, its
account where there are several, and "in a thread" for a thread's. What
was written shows only after `t` (or a click on those words below the
list), until the list is closed. `↑` `↓` choose, `Enter` or a click opens
that room or thread with its draft in the message box, `Esc` closes. The
conversation you are in is not listed: the command is typed into its
empty box.

`/polls` lists the open polls you have not voted in: the room, its
account where there are several, and the question, newest first. `↑` `↓`
choose, `Enter` or a click opens the room at the poll, where you vote
(`b` and the answer's number), `Esc` closes. The list is read when the
command is given, from what this device has loaded: a poll in a chat
never opened here, or further back than was read, is not in it, and the
line under the list says so.

`m` on a selected message asks when to remind you of it: in an hour
(sixty minutes from now), later today (three hours on, at the full hour:
at 14:20 it is 17:00; not offered from 21:00 on), tomorrow morning (the
next day at 9:00) or next week (the next Monday at 9:00). The row under
them, "Another time…" (`Enter` on it, a click, or its number), becomes
a line to type a time of your own into: a time of day (`15:30`, `9:05`:
today while that is still to come, else tomorrow), a day (at 9:00:
`today`, `tomorrow`, a weekday as `fri` or `friday`, which is the next
such day and never today, `2026-12-24`, `24.12.2026`, or `24.12.` for
the next such day), or both in either order (`fri 15:30`, `15:30
24.12.`, `2026-12-24T15:30`). The line under it says what that is read
as ("Thu 24 Dec, 15:30") while you type, or why it is no time; `Enter`
takes it once it is one, pasted text goes into the line, and `Esc`
leads back to the times. A time that has passed, a day there is none of
(30.2.) and a time the clocks leave out on that day are not taken. The
reminder is yours alone and stays on this computer; a message has one, and `m`
on it again puts it to the other time. When it is due, the status line
says so once, and a desktop notification does while the terminal does
not have the focus (where notifications are on); at the next start the
due ones are said again. `/reminders` lists them, the due ones first:
the room, its account where there are several, "in a thread", when it
is due, and the message's words where it happens to be loaded (a
reminder keeps none). `↑` `↓` choose, `Enter` goes to the message (in
its thread, where it was made in one), `d` dismisses the reminder, `r`
puts it to another time, `Esc` closes; a click puts the cursor on a
row, a second one opens it, and the words below the list can be
clicked. Going to a message does not dismiss its reminder. A reminder
whose room is no longer in the list, or whose account is not signed in
here, opens nothing and says why: dismiss it with `d`. Leaving a room
or signing an account out takes its reminders along.

`<who>` is a Matrix ID, or a name completed with `@`. A message that is to
begin with a slash starts with two (`//usr/bin` sends `/usr/bin`, `//me` the
word "/me" instead of an emote); what is
no command stays in the message box, and so does what needs a room while
none is open: it is there when you open one (after that room's draft, if
it has one; a command takes the box alone, and the draft is back in it
once the command has run). A message the account could not send into the conversation
it was written in (a thread that did not open) comes back into the
message box too; a file, a voice message, a poll or a pasted picture is
named in the notice, a file with its caption and a poll with its
question and answers. While a message is edited, what is typed is its new
text, slash or not, and no command is offered; only `/recover <key>` is
still the command, so that a key never goes into the room.

The screens of the iPhone app and the desktop GUI read their message box
by the same rule: `/me`, `//` and `/recover <key>` work there; the other
commands are refused (the screens have their own ways to most of them),
and what was typed comes back into the box.

## Several accounts

Inside mothrix: `Alt+S`, then **Accounts** (or `/accounts`). The dialog lists
who is signed in, with connection and verification state; `a` adds an
account, `r` gives one a name of its own for the tabs, `i` puts one into
IServ mode or back (an account on a school's IServ: only what IServ's
messenger has is offered, see [features.md](features.md#accounts)), `K`
and `J` move one up or down, `d` signs one out (and deletes its data on
this computer). Adding asks for the server, then user and password; leave
those two empty to sign in through the browser where the server offers
it.

From the command line:

```sh
mothrix login school.example.org --profile school   # add an account
mothrix accounts                                    # list them
mothrix                                             # start with all of them
mothrix --profile school                            # start with only this one
mothrix logout --profile school                     # remove it again
```

The first account is the profile `default`. With more than one, the room
list gets a row of tabs: `all` shows every account under a line with its
name (click the line to fold it), a name shows only that account; `a` in
the room list or `Alt+A` goes through them. What you write goes out from the
account the open room belongs to, and the status bar shows who that is.

An account is used by one mothrix at a time: a second one started with
the same account says so and leaves it out, since both would write the
same encryption keys. An account that cannot start (its session file is
damaged, the keyring does not give out its passphrase) is left out the
same way and named in the status bar; nothing of it is deleted, and
`mothrix logout --profile NAME` removes it when it is not coming back.
That signs the device out on the server too, with the session file's
token where the store no longer opens; when the server cannot be told,
mothrix says so, and the session is to be removed from another device.

Signing an account out takes its rooms out of your sections on this
computer (the account keeps its sections for its other devices and for
signing in again), so that another account signed in under the same name
does not start with them.

## Spell checking

mothrix uses Hunspell dictionaries: the system's
(`/usr/share/hunspell`, `/usr/share/myspell`) and its own
(`~/.local/share/mothrix/dictionaries`), by default for the system
language plus US English. Choose the languages in the settings (`Alt+S`,
**Spelling languages**): every installed dictionary is listed, and those
mothrix can download (German, English, Spanish, Italian, Dutch, Polish,
Portuguese, Danish); `Space` ticks one, `d` downloads it (from
LibreOffice's dictionaries), and a language ticked without a dictionary is
downloaded right away. For any other language install your system's
Hunspell dictionary, a package named like `hunspell-fr` (on Debian and
Ubuntu some with the country: `hunspell-de-de`). A chosen language without a dictionary
is named in the status bar at the start.

```sh
mothrix dictionary            # what is installed, in use, missing and downloadable
mothrix dictionary de_DE      # download into ~/.local/share/mothrix/dictionaries
```

The choice is `spell_languages = ["de_DE", "en_US"]` in the config file.
Misspelled words are underlined, the one being typed too once you stop
typing for a moment; put the cursor on one (or click it) for
corrections, `Tab` applies the first. With the cursor right behind a
misspelled word the corrections show by themselves. Ignored words are kept
in `~/.config/mothrix/words.txt`.

### LanguageTool

For grammar and style on top of spelling, name a
[LanguageTool](https://languagetool.org) server: in the settings (`Alt+S`,
"LanguageTool server") or as `languagetool_url = "https://lt.example.org"`
in the config file. While you pause typing, the message box's text is sent
to that server, so use one you trust (self-hosting is one
`docker run erikvl87/languagetool`). Its findings are underlined in a
second colour. If the server cannot be reached, the built-in check
carries on.

By default the server detects the language of each message. To pin it
down, set "LanguageTool languages" (or `languagetool_languages = ["de",
"en"]`); with several, every sentence keeps the language that fits it.

For the paid service, set the server to `https://api.languagetoolplus.com`
and enter your account e-mail and API key ("LanguageTool user" and
"LanguageTool API key" in the settings). The key is kept in the config
file, which is readable only by you. The settings do not show it: it is
typed anew there, `Enter` on the empty field keeps the one there is, and
`Delete` on its row takes it away.
