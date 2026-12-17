# What mothrix does

Everything the terminal client can do, by topic. Keys and commands are in
[usage.md](usage.md); the iPhone app is in [ios.md](ios.md).

## The room list

- Invitations, pinned chats, rooms, direct chats and low-priority rooms,
  with unread and mention counts
- An invitation is joined by opening it twice in a row: the first time
  mothrix says what it is, and any other key or click (or a minute)
  takes the question back; its menu's "Leave…" turns it down. Only your
  own key, click or tap joins: a room that opens by itself (the one open
  last time, which is an invitation now) is marked in the list instead
- Right-click a room or person for its menu: open, pin, move to a
  section, low priority, notifications
- Pin a room or person to the top (the menu, or `p`); pins use the
  standard Matrix "favourite" tag, so other clients show them too
- Rooms and people in separate sections, or mixed in one list (`m`, or in
  the settings); fold a section by clicking its header or with `z`, which
  leaves the cursor on the header to unfold it again (`Z` unfolds all);
  `J` and `K` go from section to section; a folded section shows its room
  and unread counts
- Your own sections in the mixed list: `g` puts a room or person into a
  section you name ("Work", "Family", …); `G` (or a right-click on a
  section header) renames, reorders or removes them (removing one that
  has chats or subsections asks first). Subsections one level
  deep: `Work/Clients` sits indented under `Work`
- Sections travel with the account (its account data on the homeserver,
  not encrypted): every device of it, the iPhone app too, lists rooms
  alike, under the same rules: names match regardless of case, a section
  goes once nothing is left in it, and a folded section stays folded
  when it is renamed. A change made without network is sent when it is
  back, unless another device changed the sections meanwhile: then
  theirs stand
- Rooms of your own sections in an order you give them (`<` `>` move a
  room; the sort order "own"), which goes with the account to your other
  devices; the other sections are then sorted by recent activity. In the
  iPhone app and the desktop GUI: "Order by hand" in the menu of a room
  of an own section (or "Room order": "own" in the settings), then
  "Move up" and "Move down" there
- Sort each section by recent activity, name, unread first or your own
  order (`s`, or
  click `sort:` below the list)
- Spaces: their rooms are listed under the space's name, subspaces one
  level below
- Unread view: `U`, `Alt+U` or the `unread` button shows only chats with
  something new, from all accounts and sections in one list, mentions
  first. It can list pinned rooms (settings, "Unread view") and own
  sections you mark (`u` in the sections dialog, `G`) too, read or not,
  each under its header below the unread ones: a chat of theirs with
  something new is up among the unread ones, and back in its section
  once it is read; this is kept per device. A chat that was read stays
  among the unread ones while it is open, and after that for as many
  seconds as the settings say ("A chat read"; at once by default), so
  that going on to the next unread one does not find the list moved. In the
  iPhone app and the desktop GUI: "Unread view" in the settings for the
  pinned rooms, and for a section "Also in the unread view" in its menu
  under "Own sections" there (marked `●`). The view is on again at the
  next start if that is how it was left. The sections it keeps fold there (`z`, a click or tap on
  the header) apart from the list of all chats; what is unread does not
- Next unread chat: `Alt+N` in the terminal and the desktop GUI, the
  button over the message box on the iPhone. It goes by the list as it
  is now, across all accounts, to the next chat with something unread
  after the open one
- Catching up: one pass through the unread chats of one account or one
  own section (with its subsections), so that a batch can be finished
  while new messages keep arriving elsewhere. `/catchup [name]` in the
  terminal; in the iPhone app and the desktop GUI "Catch up" in the menu
  of an account's line or an own section's header in the room list (held
  on the iPhone, a right click on the desktop). The pass takes the chats
  that are unread at that moment, in the list's order, opens the first,
  and keeps that list: "next unread" goes to its next chat while it
  runs, new arrivals are not added, and a chat it has been to is not
  gone to again. A chat read on another device meanwhile, or left, is
  passed over. Its progress ("School: 3 of 12") and the chat that is
  next show in the terminal's status line and, on the screens, over the
  message box, with "Skip" and "Stop" beside the chat that is next
  (`/catchup skip`, `/catchup stop`). Skipping passes the next chat by
  without opening it, so it stays unread; a chat that was opened is
  read, as always (mark it unread from its row's menu to have it in the
  second pass). When the pass is through, mothrix says how many chats of
  that account or section got something new meanwhile and offers a
  second pass over those, the skipped ones left out (`/catchup` again;
  "Go through them" on the screens). Nothing of a pass is kept over a
  restart
- Notifications per room: all messages, mentions only, muted, or as the
  account's own rules say (`M` goes round them); muted rooms are dimmed

## The conversation

- Messages grouped by sender, with replies, reactions, edits, room events
  and date lines; links underlined and opened with a click
- Reply, react (your nine favourites, or any emoji from the picker), edit,
  delete (asks first), forward (`f`; into a room of any account; an
  encrypted file not into an unencrypted room), pin for everyone (`p`,
  offered where your role lets you change the pinned messages; `/pins`
  reads them, where nothing is answered or edited). A reply carries the quote of what it answers in
  front (the old reply fallback), since the IServ messenger shows a reply
  as one only with it; other clients take it off. A click on a reply's
  quote, or `g` on the reply, goes to the message it answers, loading
  older messages until it is there
- On the iPhone a double tap on a message reacts with an emoji of your
  choice (settings, Messages: "Double tap reacts with"; off until one is
  set); again, it takes the reaction back. Holding a message opens a
  sheet: what can be done to it, and the favourite emoji in a row at the
  bottom ("+" for all of them). Swiping a message to the right replies
  to it
- Who reacted and who has read up to where, under a message (or only how
  many have read it, for large rooms; the settings' "Read receipts" can
  also hide them); who is writing right now. Telling others that you
  write can be switched off ("Typing notices"); your own read receipts
  are always sent
- Threads: replies in a thread stay out of the room; the first message
  shows how many there are, `t` or a click opens the thread
- Markdown both ways: `**bold**`, `` `code` ``, lists, links, quotes,
  headings; code blocks framed, each with a `[copy]` button
- Copying: a message whole (`c`), part of it with keys (`v`, then `Shift`
  with the arrows and `Enter`), by dragging over the conversation, or a
  word with a double-click
- Long messages folded after 15 lines with a `show more` link (the limit
  is a setting)
- `u` jumps to the first new message; `Ctrl+End` (from anywhere, also
  the message box) or a click on `↓ jump to newest` back to the newest;
  in the iPhone app and the desktop GUI a ↓ button over the conversation
  while it is scrolled up (and `Ctrl+End` on the desktop); what you typed
  but did not send stays with its room, also over a restart

## Pictures, files and links

- Pictures right in the conversation: sharp in kitty and Ghostty (kitty
  graphics) and in terminals that draw Sixel (foot, WezTerm, Konsole,
  Windows Terminal, xterm as VT340), as coloured half blocks in any other
  true-colour terminal. A sharp picture that has no room beside the room
  list is made smaller, with its shape kept (a Sixel one also where it
  has no room in the rows in view). Where
  its sender put a small version along that is large enough for this,
  only that is downloaded
- `o` opens the original, or any file, in the desktop's default app
- Send files with `/file <path>` (`Tab` completes the path), the `+ file`
  button, or by dropping a file onto the terminal, with a caption if you
  like (`/file picture.png | text`); pictures go with their size (as
  they are shown, turned upright) and a small preview, which a very large
  picture goes without
- `Ctrl+V` (or `Shift+Insert`, which Omarchy's paste sends) takes a picture
  (or text) from the clipboard, `/paste` sends a
  picture right away. Most terminals take `Shift+Insert` themselves and
  paste only text; where one pastes nothing, as Alacritty does with a
  picture on the clipboard, mothrix reads the clipboard itself. Kitty and
  Ghostty send nothing at all then: there `Ctrl+V` takes the picture. In
  kitty one line in `kitty.conf` gives `Shift+Insert` to mothrix alone
  (mothrix marks its window with the user variable `mothrix` while it
  runs), so that Omarchy's paste takes pictures too:
  `map --when-focus-on var:mothrix shift+insert`
- Voice messages and audio play in the background if `mpv` is installed
- Link previews (title and summary), off by default: your homeserver
  fetches the pages and so learns the links; never in encrypted rooms
- A link with a name shows the site it leads to after it: `the menu
  (food.example)`; a mail link whom the mail goes to, also those named
  after its `?` (`cc`, `bcc`)
- Opening an attachment hands pictures, sound, video and documents to the
  desktop's program for them; anything else (programs, scripts, web
  pages, and what is called like sound but does not begin like it) is
  only saved, and mothrix says where. One that says it is larger than
  1 GB is not downloaded
- A name that several people in a room go by is shown with the id
  behind it, `Amy (@amy:example.org)`, so that nobody passes for
  another by taking their name. So is a name that itself holds
  somebody else's id (`Amy (@amy:example.org)` taken as a name), and
  the copy of a forwarded message says its writer the same way. Who has
  no display name is shown by the whole id, `@amy:example.org`, not by
  its first part, which anyone on another server can have

## Polls

- Create them with `/poll` or the `+ poll` button: single or multiple
  choice, results open or hidden until the end; end your own
- Bars, counts and who voted for what; click an answer to vote, or `b`
  and its number on the selected poll (`E` ends your own)
- All three formats in use: the older `org.matrix.msc3381.poll.*`
  (Element), the standard `m.poll.*`, and the mix the IServ messenger
  sends; votes go out in the poll's own format, and answers count
  whatever format they arrive in
- The open polls you have not voted in, in one list: `/polls` in the
  terminal, "Open polls" on the search page of the iPhone's and the
  desktop's screens (until words are typed there). Each is listed with
  its room, the account where there are several, and its question (the
  screens show the answers' texts too), newest first, over all accounts
  shown; never who voted or how many, so hidden results stay hidden.
  Opening one shows its room at the poll's message, where you vote. A
  poll is gone from the list once you voted or its author ended it, and
  back when you take your vote back; the list is made when it is
  opened, and does not change while it is open. It is read from what
  this device has loaded, as the search of encrypted rooms is, and says
  so: a poll in a chat never opened here, or further back than was
  read, is missing, and so may a vote given on another device be that
  this one has not loaded. In an encrypted chat only what came
  encrypted counts. A poll inside a thread opens its room, not the
  thread (as a search hit does)

## Writing

- Several lines: `Alt+Enter` starts a new one, pasted text keeps its line
  breaks (on Windows too, where the terminal hands a paste over as typed
  keys: keys and a line break within a few milliseconds of each other are
  taken as one pasted text, which never sends; an `Enter` alone does)
- Moving and deleting by words: `Ctrl+←` `→`, `Ctrl+Backspace`,
  `Ctrl+Delete` (or with `Alt`)
- `@` and a few letters suggests room members; `Tab` makes it a real
  mention that notifies them
- `:name` suggests emoji (`:tada` → 🎉), the ones you take most first; an
  emoji picker (`Alt+E`) with every emoji by group and a search line
  (every word typed, in any order: `heart red`; whole words first, then
  the ones that start so, your favourites first among equals; the
  iPhone app and the desktop GUI find the same, in the same order)
- A format menu (`Alt+M`, `+ format`): bold, italic, strikethrough, code,
  code blocks, headings, quotes, lists and links for the word or line at
  the cursor
- The iPhone app's nsh screens and the desktop GUI have the same: the
  format button (`Aa`) beside the message box formats what is selected
  (each selected line for headings, quotes and lists), or the word or
  line at the cursor, by core's rules (`format::apply_to`); "Emoji" in
  the `+` sheet puts one from the picker into the box (favourites first);
  a message's menu has "Select text" (a page to select part of it and
  copy; texts and polls, not files), "Copy code", "Open link" (the first
  link, a mail address too) and "Earlier versions"; long messages
  fold as the setting says, with "Show more". `@` suggests members as in
  the terminal: the word at the cursor, others than yourself, those whose
  name starts with it first; forwarding lists the open room's account's
  rooms first. Core decides all of these for both front ends
- What is written and not sent stays as each room's and each thread's
  draft, across restarts: in the terminal (a thread's draft is back when
  the thread is opened again, the room's when you go back to the room),
  and in the nsh screens of the iPhone and the desktop, where it is there
  again after iOS ended the app in the background. A command with a
  secret in it (`/recover` and the recovery key) is never kept as a
  draft, in any of them. Leaving a room takes its drafts and its
  threads' along, and signing an account out (or removing one that did
  not start) takes all of its drafts; an account that only did not start
  this time keeps them. The core keeps the drafts by the same rules for
  all; the terminal and the screens each have their own file, since both
  can run at once
- Where drafts are: `/drafts` in the terminal, "Drafts" on the search
  page of the iPhone's and the desktop's screens (until words are typed
  there). Each draft is listed with its room, the account where there
  are several, and "in a thread" for a thread's, by the rooms' names;
  what was written shows only when asked for (`t` in the terminal, "Show
  what is written" on the screens), until the list is closed. Opening
  one shows its room or thread with the draft in the message box, and
  what was being written where you were stays that conversation's
  draft. The list is the drafts as they are kept: a `/recover` line is
  never in it, and a draft sent or deleted, or gone with its room or
  account, is not either
- Reminders, for yourself alone: `m` on a message in the terminal,
  "Remind me…" in a message's menu on the iPhone's and the desktop's
  screens, then when: in an hour, later today (three hours on, at the
  full hour; not offered from nine in the evening), tomorrow morning
  (9:00) or next week (Monday, 9:00), or a date and time of your own:
  typed ("15:30", "tomorrow 7:30", "fri", "24.12. 15:30", "2026-12-24"),
  in the terminal as "Another time…" under the times, on the screens in
  a field under them, where a calendar picks one too. The iPhone app
  asks none of this: "Remind me…" opens iOS's wheels for the date and
  time at once, and "Done" sets the reminder. What mothrix read
  it as ("Thu 24 Dec, 15:30") shows before it is taken, or why it is no
  time (one that passed, a day there is none of). Nobody else sees it (a pin is for
  everyone in the room), and it stays on this device: no server hears of
  it, and it does not travel to your other devices. A reminder names its
  message and keeps who wrote it and its words in one line, as they were
  then, in mothrix's own private file on this device (the iPhone's
  notification says them). A message has one reminder;
  asking again puts it to the other time. When its time has come,
  mothrix says so once (the status line in the terminal and a desktop
  notification while you look elsewhere, a notice on the screens), and
  again at the next start. `/reminders` in the terminal and "Reminders"
  on the search page of the screens list them, the due ones first, each
  with its room, the account where there are several, "in a thread"
  where it was in one, and when it is due; opening one goes to the
  message, in its thread where it was made there, and each can be
  dismissed or put to another time. One whose room is no longer in the
  list, or whose account is not signed in here, opens nothing and says
  why; it is there to be dismissed. Leaving a room and signing an
  account out take their reminders along. The terminal and the screens
  each keep their own. The terminal and the desktop GUI have to run for a reminder to be said;
  the iPhone tells it with a notification of its own at its time, also
  while the app is closed (if its notifications are allowed): the room,
  who wrote the message and what. A tap on it opens the message
- The message box is read by one rule in the terminal and on the screens
  of the iPhone and the desktop: `/me` sends an emote, `//` a message that
  begins with a slash (`//usr/bin` sends `/usr/bin`), anything else that
  starts with `/` is a command and never goes out as a message, nor is
  the room told that you are typing it. The screens carry out
  `/recover <key>` (as the settings' recovery key does) and refuse the
  terminal's other commands, with the text back in the box
- A double-click on a file or picture opens it
- Spell checking while you type, several languages at once, offline
  (Hunspell); the languages chosen in the settings, where missing
  dictionaries are downloaded or named with where to get them; optional grammar and style checking by a LanguageTool server
  you name (see [usage.md](usage.md#spell-checking))

## Search

- `Ctrl+F` or the `search` button: in the open chat or in all chats;
  `Enter` on a result jumps to the message. It searches what this device
  has loaded (encrypted rooms included) plus the server's search for
  unencrypted history. An edited message is found by its words as last
  edited, not by those edited away. What is typed finds a word whatever
  marks its letters have, here and wherever a room or a person is found
  by name: "noel" finds Noël, "muller" and "mueller" Müller, "strasse"
  Straße (the server's own search, for unencrypted history this device
  has not loaded, looks for words as they are written: it is asked for
  what was typed and for what that may be with umlauts, "müller" for
  "mueller" or "muller", so a name with another mark, like Noël, is
  found there only once its messages are loaded). On the iPhone the search lists the chats whose
  name has the words too, as they are typed (also those the unread view
  leaves out)

## Rooms and people

- The open room's info beside the conversation (`Alt+I` or a click on
  its name), following the room you open, with its settings as a second
  page; where the terminal is too narrow for it, a dialog
- Room info (`i`, `/info` or the right-click menu): topic, address,
  encryption, and everyone in the room with their role (admin,
  moderator, creator, or their level where it is none of these: "level
  75"); from there invite,
  start a direct chat, rename the room, set its topic, leave; where you
  moderate, remove or ban people (and let them back) and delete their
  messages; where you may, give people a role (member, moderator, admin),
  the invited too. Only what may be done to the person chosen is offered:
  no chat, verification, removal or ban for yourself, no removal or ban
  of someone whose role is as high as yours, letting back only with the
  right to remove as well as to ban; removing and banning are asked
  about first
- Room settings (`s` in the room info): who may join (only who is
  invited, who asks and is let in, anyone), who can read the history
  (members, all of it or since they came; anyone), turning encryption on,
  and which role may do what (write, react, delete their own messages,
  notify everyone with @room, invite, remove, ban, delete others'
  messages, pin, change the name, topic, picture, address and settings,
  ban or allow servers, upgrade the room, change permissions; the
  default role, the level of everyone without one of
  their own, which is only ever put back to member, never raised). What
  you may not change is shown but not offered. Each choice says what it
  means where its words do not (anyone may come in, the messages are read
  without joining, a change of the history counts from now on, bridges
  and bots lose an encrypted room), and a row says why it cannot be
  changed where that is not your role (set by another app, encryption
  once on). The iPhone app's nsh screens and the desktop GUI have the
  same in a room's info: a person's menu with what may be done to them
  and nothing else (the same rule as the terminal's, Rust's
  `member::offered`), removing and banning asked about first, the
  banned to let back, and the settings as rows whose choices, with what
  each means, Rust offers (`RoomSettings::rows`); they ask once more only
  before what cannot be undone (turning encryption on)
- The earlier versions of an edited message (`h` on it)
- `/room <name>` makes a new private (encrypted) room, `/dm <who>` starts
  a direct chat, `/join <#room:server>` joins one, `/invite <who>` invites

## Encryption and verification

- End-to-end encryption, with `/recover <recovery key>` to read older
  messages
- In an encrypted room, a message that came unencrypted says so
  ("⚠ not encrypted": anyone on the way, the server first, can have
  written it under that name), and one whose sender's identity does not
  hold says "⚠ sender not verified"; a poll counts only votes that came
  encrypted
- Verify this device against another of yours, or another person, by
  comparing emoji (`/verify`, `v` on them in the room info, or accept the
  request that pops up); "They match" is offered only while all seven
  emoji are on the screen
- A dialog the terminal is too small to show says so and takes no key
  but `Esc`: nothing is confirmed unseen
- Key backup from inside mothrix: `/backup` sets it up and shows the
  recovery key once; `/reset-identity` starts over when no device and no
  key is left (in the iPhone app's and the desktop GUI's settings: the
  account's menu, **Reset identity…**, with the account's password)
- An account's keys and what it has read are encrypted on disk, with a
  passphrase kept in the system's keyring (GNOME Keyring or KWallet, the
  macOS Keychain, the Windows Credential Manager; on the iPhone its
  Keychain): see [configuration.md](configuration.md)

## Accounts

- Several accounts at once, on the same or different servers: each under
  its own line in the room list, or one at a time through the tabs above
  it (see [usage.md](usage.md#several-accounts))
- A name of your own for each account, for the room list and the menus:
  `r` in the terminal's accounts dialog, **Rename…** in the account's
  menu in the iPhone app's and the desktop GUI's settings (kept on this
  device; empty: the profile's name again)
- Sign-in through the browser (single sign-on) or with a password (the
  iPhone app and the desktop GUI: with a password only)
- Where the homeserver sends an account's push notifications (phones,
  old installations): listed and stopped from the account's menu in the
  iPhone app's and the desktop GUI's settings (**Push notifications…**),
  or with `mothrix pushers`
- **IServ mode** for an account on a school's IServ, whose messenger has
  less than Matrix: `i` in the terminal's accounts dialog, **IServ
  mode** in the account's menu in the iPhone app's and the desktop GUI's
  settings (kept on this device). Its rooms are then never listed under
  spaces, no thread is started (one that is there opens), no new room or
  direct chat is made (joining and invitations stay), a room has no
  notification setting of its own, and nothing of encryption is offered:
  no verifying, key backup, recovery key, identity reset or encrypted
  room. Leaving rooms and deleting messages stay

## Notifications

- Desktop notifications for new messages, with the moth, via
  `notify-send`; in kitty the terminal shows them itself, and clicking one
  brings mothrix to the front with that chat open. On Windows they are
  toasts; a click opens the chat. They say who wrote and the message's
  first line; "Notifications show" in the settings (`notification_text`)
  makes them name only the room, for a screen others see

## Look and feel

- Mouse for everything: click rooms, messages, poll answers, reactions,
  buttons; the wheel scrolls either pane
- The keyboard for everything as well
- The room list as wide as you like: drag its border or press
  `Alt+Shift+←` `→`; the room info beside the conversation the same way
- Seven colour themes, by default `mothrix` (the logo's colours), and
  your own (see [configuration.md](configuration.md)); the terminal's own
  background is left alone
- On Omarchy, the theme `omarchy`: the colours of Omarchy's current theme,
  changing with it while mothrix runs (the default where no theme was
  chosen)
- Themes another program writes into `~/.config/mothrix/themes/`, followed
  while mothrix runs: Noctalia's through its template
  (`packaging/noctalia/`), matugen's, wallust's or pywal's through one of
  theirs; the desktop GUI offers and follows them too
- A help (`Alt+H`, `?` or `/help`) with every key and command, narrowed by
  what you type, showing your own keys too
- Your own keys: any shortcut, and the letters of the room list, the
  conversation and the selected message, get other keys or none, in the
  settings (**Keys**: press the new key) or the config file; a key given
  to one is taken from what had it. The desktop GUI has the shortcuts
  that work everywhere with the same keys (Ctrl+K finds a room by name
  as the terminal's filter does: in the room list's order, invitations
  too, folded sections and the unread view set aside,
  Alt+↑ ↓ go through the rooms, round at the ends and past invitations,
  as in the terminal, Alt+M and Alt+E format and pick an emoji
  from the message box, …), listed in its settings
- A settings dialog (`Alt+S`) for theme, room order, pictures,
  notifications, spell checking, and the rest; it says which mothrix
  this is (the version, and the commit for a build that is not a
  release), as `mothrix --version` does; so does the About of the iPhone
  app's and the desktop GUI's settings, with a link to the source code
- "What's new" in the iPhone app's and the desktop GUI's settings
  (About): what each release brought, newest first, from the
  CHANGELOG.md the program was built with (also offline), its own
  version marked
- The iPhone app's nsh screens and the desktop GUI have the terminal's
  preferences in their settings, with its words and notes (what a link
  preview tells your server, what LanguageTool and GitHub get) and its
  choices (long messages folded after 8, 15 or 30 lines or shown in
  full; read receipts as names, how many, or hidden): room order, the
  room list, pictures in chats, long messages, spell
  checking (on the desktop with the terminal's dictionaries and ignored
  words; the iPhone spells by itself), on the desktop LanguageTool's
  server, languages and account (the iPhone never asks one), the proxy,
  and on the desktop looking for updates. Own
  sections are listed as in the terminal's sections dialog: a
  subsection in the unread view with its parent is marked so, and a
  section moves only among its siblings. On the
  desktop the message box underlines misspelled words in red and
  LanguageTool's findings in amber, as the terminal does, and a bar
  above it offers their corrections and "Ignore" (the word at the
  cursor first); Enter sends, Shift+Enter is a new line
- In reach of the thumb on the iPhone: what is done from the room list
  sits in a bar at the bottom (without "New" where every account is in
  IServ mode); the unread view can list its chats from the bottom up,
  the first one just above the bar (settings, "Unread chats": at the
  bottom); a room's row pulled to the left is read (or, with nothing
  new in it, marked unread), pulled to the right pinned or unpinned;
  in a conversation the room's name in the bar opens its info, and a
  button over the message box (settings, "Next unread chat"; it can be
  switched off) opens the next chat with something
  unread, without going back to the list; the search has its field at
  the bottom, above the keyboard, and what it finds grows upwards from
  it
- A room is marked unread from its menu in the iPhone app's and the
  desktop GUI's room list ("Mark as unread"; reading it clears the mark)
- The moth is in the iPhone app's room list: beside the name in the bar at the top,
  faded behind the rooms (and there on the desktop too)
- Updates itself: the release files from GitHub look for a new release
  daily and install it on `/update` (or `mothrix update`), checked against
  a signature; packages leave it to the package manager
  ([updates.md](updates.md))
- Number emoji (1️⃣ … 9️⃣, 0️⃣) show as ❶ … ❾, ⓿ on Windows, whose
  terminals draw them as a bare digit; copied, they are the emoji again

## Not there yet

- Sharp pictures inside terminal multiplexers (tmux, screen: use
  `images = "blocks"` there)
- Servers that only offer the newer OAuth login
- The server must support sliding sync (Synapse and Continuwuity do)
