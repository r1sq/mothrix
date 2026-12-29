# Changes

What each release brings, as its page on GitHub says it. The text under a
version is that release's notes.

## 0.27.2

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Security

- The terminal shows on a poll, as on every other message, that it came unencrypted into an encrypted room or that its sender does not hold. Such a poll looked like any other before.

### Fixed

- A message you edit, or one that comes back because it could not be sent, keeps its @-mentions. Sent again, the people in it were no longer mentioned.
- Of two people with the same name in a room, the one you picked last from the list is mentioned. It could be the other one.
- An @-name in `code` stays as you typed it, and nobody is notified for it.
- A poll shows an answer somebody changed. It could go on showing the old one until the room was opened again.
- In the terminal, changing the first line of a room's topic keeps its other lines, and Enter without a change sends nothing.
- On the iPhone and in the desktop GUI, a poll that is not complete stays on its page and says what is missing, instead of being thrown away.
- On the iPhone and in the desktop GUI, pictures of rooms and of your own account that could not be loaded (no network at the start, for one) are asked for again.
- On the iPhone, leaving the app twice in a row could end it in the background.
- On the iPhone, the second of two notifications answered shortly after one another could fail, and messages written right after answering one could stay on "sending".
- On the iPhone, switching to another app while key backup is being set up gives it time to finish, instead of breaking it off halfway.
- On the iPhone, a voice message that a call or leaving the app ends says "interrupted", and what was recorded can still be sent.
- On the iPhone, when sharing several files fails partway, only the ones not sent yet are sent on the next try.

## 0.27.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Security

- The Matrix SDK is updated for six security problems, one of them critical. A malicious homeserver could get at the history of encrypted rooms through a verification by emoji or QR code, a recovery key being entered, or the invitation a verification sends; and messages in a newly created encrypted room could go out unencrypted. Everybody should update.
- On Linux, one crafted message on the desktop's D-Bus could cut mothrix off from notifications and the keyring.

### Fixed

- On the iPhone the app was ended by iOS in the background while something was still being written; it now closes its files before it is suspended.
- On the iPhone a tapped notification could show "the store is closed" and no messages.
- On the iPhone and in the desktop GUI, a long message opened with "Show more" folded again by itself.
- `/reset-identity` with a wrong password no longer leaves key backup off.
- After a change of the network, a dead connection is noticed within about 15 seconds instead of holding everything up for minutes.
- Messages could show twice after mothrix had fallen behind in a busy room.
- The desktop GUI's hints ("To the newest message", "Skip it", what is wrong with a marked word) are shown as hints of their own while the pointer rests on them.

## 0.27.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- In kitty, Omarchy's paste (Shift+Insert) can take a picture from the clipboard too: add `map --when-focus-on var:mothrix shift+insert` to `kitty.conf`, which hands that key to mothrix alone (mothrix marks its window while it runs). In Alacritty it works without that. Ctrl+V takes pictures in every terminal, as before.

### Changed

- "Pin" is offered only where your role in the room lets you change the pinned messages, and Reply and Edit are no longer offered among the pinned messages.
- Sharing a file larger than 40 MB from another app into mothrix on the iPhone is refused with a message that says to send it from the chat (the share extension had been ended by iOS on large files).
- In the terminal, a command typed while no room is open keeps the message box to itself when a room opens; the room's draft comes back once the command has run.
- On Windows, a pasted text with a line break in it is never sent by that line break, also when it ends in one or the mouse moved while it was pasted.
- The terminal's recovery key, shown once, waits for a window large enough to show it whole; Esc no longer closes it unseen.

### Fixed

- A recovery key typed as `/recover …` into a message being edited became the message's new text, sent into the room; it now runs as the command. The terminal no longer offers commands or file paths while a message is edited.
- On the iPhone, tapping a chat found in the search did nothing: the keyboard took its correction of the name first, and the chat tapped was gone from the list. The search fields correct nothing now.
- Text the server would not take for sending (a room one was removed from, for one) was lost; it now comes back into the message box with the reason.
- A pin, a vote or ending a poll could land in another room when that room opened just before it arrived.
- Accepting an invitation to the room that was open (after being removed and invited again) did nothing.
- Several reminders due at once made no desktop notification, and with several accounts a reminder could be said to be in a chat "that is not listed" and not notified. In the terminal a reminder's notification no longer waits for the next key.
- "In an hour" was missing during the repeated hour when the clocks go back, and some typed times were refused for a change of the clocks on a day they would not use.
- On the iPhone, a reminder's time picked on the wheels was years off with the Buddhist or Japanese calendar set on the phone.
- Among the pinned messages, every scroll up said "Could not load earlier messages".
- `/backup` right after the start could set up a new backup and make the recovery key written down no longer work; it now says to try again in a moment.
- Leaving a room left it in your own sections, so a section of only that room never went away; catching up through a renamed section lost the section.
- A notification's Reply on the iPhone could run past the time iOS gives it; a voice recording could start, with no way to stop it, when the microphone was allowed after the screens had given up waiting.
- On the iPhone, going back from a thread and its room at once brought the room back; a search hit was sometimes scrolled away again while pictures loaded.
- The desktop GUI's engine took an action written as a list, which got past the check that keeps the screens from reading files.
- The search's line under a hit showed the message's start where the word was found through "ss" for "ß" or "ue" for "ü"; such spellings of a decomposed umlaut were not found at all.
- Ctrl+Backspace and Ctrl+arrows split an accented letter or a keycap emoji in the message box.
- The command list above the message box took Enter in a terminal too low to show it; dialogs too low for their fields (reset identity, add account) took Enter while the field was not shown.
- A huge `unread_linger` in the config ended the program; a LanguageTool address ending in `.box` was reached without encryption; a dictionary download that failed halfway could leave a mixed dictionary.
- Read receipts the server kept refusing were sent every few seconds in a busy room; a verification request could hold up syncing for 3 seconds; a vote that did not go out took the poll off `/polls`.

## 0.26.4

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- A chat opened while its server did not answer stayed unread and without its earlier messages, also after the server was back. The read receipt and the first page of earlier messages are now asked again by themselves, after a wait that grows from 5 seconds to 5 minutes, until they go through.
- "Load older" that fails says so ("Could not load earlier messages: …") instead of doing nothing.

## 0.26.3

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Changed

- On the iPhone, "Remind me…" on a message and "Another time" on a reminder open the wheels for the date and time at once, and "Done" sets the reminder. The list of offered times is no longer shown there; the desktop GUI and the terminal keep it.

### Fixed

- A reply sent from IServ's messenger to a message of several paragraphs showed the quoted message again in front of the answer, as lines of HTML (`><p>…</p>`). Only the answer is shown now, with the line that says what it replies to.
- `mothrix events` says where a message's plain text holds HTML tags, by the tags' names.

## 0.26.2

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Changed

- On the iPhone, "Pick a date and time…" for a reminder opens iOS's own wheels to scroll through, in place of the calendar. The desktop GUI keeps the calendar.
- The iPhone's notification of a reminder says the room, who wrote the message and what ("Reminder: Lunch Club", "Amy: See you at noon"). For that a reminder now keeps the sender's name and one line of its message, as they were when it was made, in mothrix's private file on the device; in the terminal and the desktop GUI too, where the list of reminders now shows that line also while the message is not loaded. A reminder made before this update still says "A message in" and the room.

## 0.26.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- The iPhone app tells a reminder with a notification at its time, also while the app is closed or in the background: "Reminder", with the room's name and never the message's words. A tap opens the message. A reminder that is dismissed or put to another time takes its notification along. iOS has to allow mothrix's notifications, and the "notifications" switch in mothrix has to be on. While the app is in front it says the reminder itself, as before.

### Fixed

- On the iPhone, "Remind me then" needed two taps while the keyboard was open: the first only closed the keyboard.

## 0.26.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- A reminder can be set for a date and time of your own, and put to another one the same way. In the terminal the list of times has "Another time…": type it there, as `15:30`, `24.12. 15:30`, `2026-12-24 15:30`, `tomorrow 8:00` or `friday` (a day alone means 9:00, a time alone today, or tomorrow when it has passed). What mothrix read is shown under it before you take it, and a time that has passed or does not exist is not taken. In the desktop GUI and the iPhone app the page "Remind me" has the same field, and "Pick a date and time…" opens a calendar with a time.

## 0.25.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- In the desktop GUI and the iPhone app, a message that was being looked for (a search hit, the message a reply quotes) could be scrolled to in another chat, when that chat was opened in the moment the message was loaded.
- Going to a message that cannot be looked for at all now says that it could not be loaded, and no longer keeps saying that it is loading.
- In the desktop GUI and the iPhone app, going to another message gives up the one gone to before at once.
- In the terminal, the text of a message that was not sent is said to be kept as a draft only when it was kept.

Thanks to helmbrandt, whose pull requests these four points come from.

## 0.25.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- Drafts: `/drafts` in the terminal, and "Drafts" on the search page of the desktop GUI and the iPhone app, list the messages begun and not sent, by account, room and thread. One opens its conversation with its draft. What is written is shown only when asked for (`t` in the terminal).
- Catching up: `/catchup NAME` goes through the unread chats of one account or one own section in the order they had when it began, so that a busy chat does not pull back. The status line says how far it is ("School: 3 of 12"); `Alt+N` opens the next one, `/catchup skip` passes it without opening it, so that it stays unread, and `/catchup stop` ends the pass. At the end it says how many chats got something new meanwhile, and `/catchup` goes through those. In the desktop GUI and the iPhone app, an account's line and an own section's header offer "Catch up" in their menu (held on the iPhone, a right click on the desktop), and the button for the next unread chat shows the progress, with Skip and Stop.
- `Alt+N` opens the next unread chat in the terminal and the desktop GUI, also without a pass. The key can be changed (`next_unread`).
- Open polls: `/polls` in the terminal, and "Open polls" on the search page of the desktop GUI and the iPhone app, list the polls that are not ended and that you have not voted in, with account, room and question; one opens its room at the poll. Only polls this device has loaded are listed, and no results are shown there.
- Reminders: "Remind me" on a message (`m` in the terminal, the message's menu in the desktop GUI and the iPhone app) sets a private reminder for in an hour, later today, tomorrow morning or next week. When it is due mothrix says so, with a notification where the terminal is not in front, and again at the next start. `/reminders` in the terminal and "Reminders" on the search page list them: open the message where it was written, dismiss the reminder or take another time. Reminders are kept on this device only, without the message's text; nobody else sees them. The iPhone app says nothing about a reminder while it is closed.

### Fixed

- A search in all chats repeated after one account was shown alone could list hits from the other account, whose answer to the first search came late.
- Going to a message that had to be loaded first (a search hit, the message a reply quotes) could move the selection away again when an earlier such request was answered late, also in a chat opened meanwhile, or say there that the message could not be loaded.
- In the terminal, the text of a message that was not sent because its thread did not open could be put into the message box of another thread of the same room. It is kept as the room's draft now.
- In the desktop GUI and the iPhone app, two messages could count as one row when the conversation was built anew. This was not seen to happen; it is ruled out now.

## 0.24.2

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Changed

- In the desktop GUI and the iPhone app, who is writing is said right under the messages, above the button for the next unread chat, not below it.

### Fixed

- With spell checking on, typing could keep a processor core busy: the corrections for a marked word were searched for in the dictionaries again and again (a search takes up to a quarter of a second with the German dictionary). In the terminal that happened at every key while a word in the middle of a message was changed, in the desktop GUI and the iPhone app at every pause in typing, for the same words. They are now searched for once per word, and in the terminal only when typing pauses or the cursor is moved onto the word.
- In the desktop GUI and the iPhone app, the whole conversation could be drawn again when a message arrived, which showed as a flash; only the new message is added now.

## 0.24.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- A reply that its sender edited in IServ's messenger showed the quoted message once more in front of its text, as raw HTML (`<mx-reply>`, links to matrix.to with their previews). It now shows its own words alone; so do a reply to such a message, in the line it quotes, and the message's earlier versions.

## 0.24.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- On the iPhone, a picture opens in a viewer of the app's own: pulled down (or with ✕) it closes, pinched or tapped twice it is larger, and it can be shared. Other files open in Quick Look as before.

### Changed

- Testers of the iPhone app get no mail about each new TestFlight build; it is in their TestFlight app all the same.

### Fixed

- In the desktop GUI and the iPhone app, every page was made anew whenever an account's sync state changed, the conversation shown with it: its messages went and came back, each time the app came to the front, and it could jump while a room opened.

## 0.23.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- On the iPhone, the button to the next unread chat can be switched off (Settings, "Next unread chat"; next_unread_button).

### Changed

- On the iPhone, a message is replied to by a swipe to the left. A swipe to the right is the system's alone: back to the room list, from anywhere on a conversation.
- A search in all chats also asks the server for what was typed with its umlauts: "mueller" and "muller" find "Müller" there, "strasse" finds "Straße". A server looks for words as they are written, and little of the other chats is loaded on this device.

### Fixed

- In the desktop GUI and the iPhone app, a conversation that opens is put where it starts before it shows, and kept there while its messages and pictures come; it jumped and glided about.
- In the desktop GUI and the iPhone app, a poll with a long line of voters was wider than the screen.

## 0.22.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- What is typed finds a word or a name whatever marks its letters have: "noel" finds Noël, "muller" and "mueller" find Müller, "strasse" finds Straße. In the message search, where a room is found by its name, in the rooms to forward to and for @-mentions. (A server's own search, for unencrypted history this device has not loaded, matches as the server does.)

### Fixed

- On the iPhone, the button to the next unread chat covered the newest messages. It is in a line of its own over the message box now.

## 0.21.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Added

- In the unread view, a chat that was read stays among the unread ones while it is open, and after that for as many seconds as the new setting "A chat read" says (`unread_linger`; at once by default). Going on to the next unread chat then does not find the list moved.

### Changed

- In the desktop GUI and the iPhone app, a conversation with unread messages opens at the line over them, not at its end.

### Fixed

- A search in all chats left out messages that a search in one chat found: of a server's hits (unencrypted rooms) only its first few were taken. They are now asked for newest first, page after page.
- In the desktop GUI and the iPhone app, a new message coming in at the end of a conversation could make it stutter.

## 0.20.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Changed

- In the unread view, a chat of a section it keeps (the pinned rooms, an own section picked for it) is up among the unread ones while it has something new, and back under its section once it is read. In the terminal, the desktop GUI and the iPhone app alike.

### Added

- A room can be marked unread, from its menu in the room list of the desktop GUI and the iPhone app ("Mark as unread"); reading it clears the mark.
- The iPhone app, in reach of the thumb:
  - The unread view can list its chats from the bottom up, the first one just above the bar (Settings, "Unread chats": at the bottom).
  - A room's row pulled to the left is read (or, with nothing new in it, marked unread); pulled to the right it is pinned or unpinned.
  - In a conversation, a button at the bottom names the next chat with something unread and opens it, without going back to the list.
  - The search has its field at the bottom, above the keyboard; what it finds grows upwards from it.
  - The room's name at the top of a conversation opens its info.
  - The bar of the room list has no "New" where every account is in IServ mode.

## 0.19.3

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

A second full review of the source; these are its fixes.

### Fixed

- In the settings of the desktop GUI and the iPhone app, OK on the empty field of the LanguageTool key or of a proxy with a password wiped it. A press on such a row now offers "Change…" and "Clear"; OK on the empty field keeps what is stored.
- While the iPhone app was in the background, a picture's download could still start. It now waits until the app is back.
- In the terminal, "+ poll" and "+ file" replaced what was written in the message box, and a message being edited. They now only work on an empty box.
- Pasting a picture or dropping a file while editing a message in the terminal no longer sends it into the room.
- Deleting an own section in the terminal asks first.
- A room's settings, or a forward dialog, in a terminal too low to show them no longer act on what you cannot see.
- The search could show a message of an encrypted room that had come unencrypted, or the server's version of an edit, as if it were the room's own. It now finds only what was decrypted here.
- A file or a voice message started in one conversation of the app or the GUI no longer goes into another one opened meanwhile.
- A forwarded copy names its writer as the room showed them, with their Matrix id where the name alone could be mistaken.
- kitty kept every wide picture's bytes for the whole run; it now keeps at most 32 MiB of them.
- The desktop GUI's start no longer takes away an unpacked copy another running GUI uses, on file systems without locks either, and cleans up after an unpacking that failed.
- On the iPhone, the screens can only send files the app itself made ready, and only open or share files it fetched.

### Changed

- Someone without a display name is shown by their whole Matrix id (`@amy:example.org`), no longer by its first part, which anyone on another server can have too.
- A display name that contains what looks like someone else's Matrix id is shown with the real id behind it.

## 0.19.2

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

A full review of the source; these are its fixes.

### Fixed

- Editing a `/me` message kept its words but made a plain message of it; a message that only began with "/me " became one when edited. Both stay what they were, in every front end.
- The desktop GUI and the iPhone app never deleted the attachments you had opened (decrypted ones too) nor pasted pictures; like the terminal, they now delete them after a day.
- The desktop GUI on Windows looked for its folder where Windows has none and so likely did not start; it now uses the system's cache folder and says what went wrong in a message box. (Not yet run on Windows.)
- `mothrix logout` and `mothrix update` print what a server said without its control characters.
- kitty cut off the right part of a picture wider than the conversation; it is shown whole and smaller.
- In the terminal's settings, Enter on the empty field of the LanguageTool key or of a proxy with a password wiped it. Enter now keeps it; Delete on the row clears it.
- A room info, search or emoji picker in a terminal too low to show its list no longer acts on what you cannot see.
- A dictionary download that went wrong could delete the installed dictionary.
- A picture that failed to load is asked for again; a failed look for a new release is made again in an hour, not a day.
- The desktop GUI repairs an incomplete unpacked copy of itself, and leaves another running version's alone.
- On the iPhone, sending a large file or film no longer reads it into memory whole, and a shared picture with an odd file name is no longer dropped silently.
- A password asked for in a dialog of the app or the GUI goes out as typed, spaces included.

### Changed

- Someone whose display name another person in the room has too is shown with their Matrix id, so one cannot pass for the other.
- An attachment that says it is larger than 1 GB is not opened or forwarded.
- The desktop GUI's notice that its engine ended stays on the screen.

## 0.19.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Changed

- The desktop GUI and the iPhone app are built with nsh 0.9.0 (before: 0.8.0), which draws their screens.
- The libraries mothrix is built from are their newest versions, among them the ones for TLS (rustls, aws-lc).

## 0.19.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **What's new**, in the settings' About of the app and the desktop GUI: each release's changes, newest first, the version you run marked.
- The desktop GUI's About says which mothrix runs and links its source code, as the iPhone's does.

### Changed

- A member whose power level is none of the usual ones shows as "level 75" (and so on) beside their name, in the terminal and on the screens alike; a plain member shows nothing.
- In the terminal, Ctrl+A and Ctrl+E go to the start and end of every field, and an Alt key bound to nothing types nothing in the message box either. The help lists the message box's editing keys, the keys of "Copy part" and the room info's `q`.
- A command typed after spaces gets its suggestions too.
- The app's screens and the desktop GUI word a room's newest message, a deleted message and one that cannot be decrypted as the terminal does.
- The link previews setting says what happens: your server fetches the pages and so learns the links; previews are never asked for in encrypted rooms.
- `--help` says that `-p` is `--profile`, that `--room "a>b"` opens one room and then the next, and that `--say` refuses a command line other than `/me`.

### Fixed

- The iPhone app no longer reads a room's people from its store a moment after a change while it is in the background (which iOS can end the app for).
- An IServ room not yet in a room list still loading offered encryption and its notification setting in the app and the desktop GUI.
- Changing the spelling languages in the terminal now goes the way every setting does (they are tidied, and what follows from a change happens).
- On the desktop, signing out and removing an account said "This phone forgets …".
- The docs say what is there: who is writing always shows (only your own typing notices can be switched off), there is no swipe on a room in the app, browser sign-in is not in the desktop GUI either, and more keys and settings are named.

## 0.18.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

(0.18.0 was tagged but never released: its desktop GUI did not build. Its changes are these.)

### New

- **IServ mode, per account**, in every front end (`i` in the terminal's accounts dialog, the account's menu in the app and the GUI): for an account on IServ's messenger, mothrix offers only what that messenger has: no spaces, no new threads, no new rooms or direct chats, no notification setting per room, nothing of encryption.
- **The unread view** shows what is unread on top and the sections it keeps (pinned rooms, own sections picked for it) below. Spaces are off and pinned rooms are in the unread view by default.
- **iPhone**: a message swiped right is replied to; holding a message opens a sheet with your favourite emoji; a double tap can react with an emoji you choose (off by default); the search page lists the chats found as you type. The classic screens are gone; Settings has About (version, source code, send the log).
- **Search finds edited messages by their newest words**, and no longer by the words edited away.
- **A mail link says everyone it sends to**, including those named after its `?` (to, cc, bcc).

### Changed

- `M` on a room goes round its notification settings back to the account's own rules too.
- Help and notices name the keys you gave in the keys dialog; the search and section dialogs close with the key that opened them.
- `/me`, `/file` and `/recover` without what they need stay in the message box with a word on how they go.
- A proxy or LanguageTool address with a password in it is shown without it, in every front end's settings and in notices.
- Pictures in a conversation are fetched as their sender's small version where that has enough pixels.
- A file, voice message or poll refused because its conversation is no longer open is named in the notice.
- The app's screens and the desktop GUI redraw only the messages that changed, and send the room list and settings only when they changed.

### Fixed

- After signing an account out, what was typed in its room no longer moved into the next room opened (where Enter would have sent it to another account).
- `mothrix pushers add --profile NAME` registered the push for "default"; `--room`, `--say` and `--size` work before `--snapshot` too.
- The first message in a room marked as unread did not notify.
- Opening a chat with a draft in the desktop GUI told the room you were typing; a key pressed in another room's box no longer tells the open room.
- A voice message being recorded on the iPhone went on recording after its message box went away.
- In the info panel, `?` and pasted text now go into its field (invite, name, topic).
- A broken config file no longer makes the app and the GUI run silently on defaults and offer every account for removal; it is said, as the terminal says it.
- Two sign-ins at once into the same account name could delete each other's files.
- While the open room was missing from a room list still loading, commands could go to another account.
- In the unread view, a subsection kept there was hidden when its parent was folded in the list of all chats.
- Names of many lines or thousands of characters are cut to one line also in quotes, membership lines, the room list and pushes.
- Links and files opened left a finished process behind each; the open room's task outlived a backend that ended on an error; on the iPhone, work already started touched the store after the app was paused.
- Esc in the conversation with no message selected now leads back to the message box.
- People picked with @ stay with a draft, and are not sent along with an edit.
- Another conversation opened in the app no longer shows the last one's messages until its own come; a link preview that did not come is asked again.
- The share sheet's cancel no longer deletes the files while it sends.
- In the terminal, a tab in the message box shows as a space and no longer puts the cursor and clicks off; the cursor in one-line fields sits right after emoji with a skin tone or joined ones; a long paste no longer stalls; dragging over a picture no longer blanks strips of it; "Copy part" keeps accents and emoji whole.
- Room names of many lines or thousands of characters are cut to one line in the room list, search, pushes and notices.
- Updates on Windows: a second mothrix still running from the old program no longer stops the next update.

### Security

- A link's text names its site only where an address begins it: `bank.example://evil.example` no longer hides where a link leads.
- Section names lose control characters and bidi overrides; a push target's name is cleaned for the screens.
- An HTTP client that cannot be made with the configured proxy reaches nothing rather than going around it.
- The desktop GUI's engine takes a file by its path only from its own file dialog, not from the screens.
- `/Recover KEY` in any case is never kept as a draft.

## 0.17.3

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

(0.17.2 was tagged but never released; its changes are these.)

### Added

- **A reply leads to the message it answers**: in the terminal `g` on a selected reply (or the "Quoted" button), or a click on its quote line, selects that message, loading older messages until it is there. The app's screens offer "Go to quoted" in a message's menu, beside a tap on the quote.
- **`Shift+Insert` pastes** like `Ctrl+V` (a picture or text from the clipboard); Omarchy's paste (Super+V) sends it.

## 0.17.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- **A reply to an older message showed no quote at all**: when the message it answers was not among those loaded, its quote was taken out of the text and nothing was shown in its place. That message is now fetched, and the reply shows what it answers (seen with IServ's messenger, but true of every client).
- **`mothrix events`**, for reporting what another client sends, now says how each message's text is built (its lines, which are quoted, its HTML tags) instead of only `<text>`, still without a word of it. `--limit` works after `--profile`, a room is taken by its whole name before one that only contains it (several of those are listed instead of one picked), and a room id is matched as it is written.

## 0.17.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Sharp pictures that fit.** In terminals that draw Sixel (Windows Terminal, foot, WezTerm, Konsole, xterm), a picture too wide for the conversation or too tall for the rows in view is made smaller, with its shape kept. Before, it fell back to coloured half blocks, so the same picture was sharp or blocky depending on the window.
- **Folding in the unread view.** The sections the unread view keeps (pinned rooms, your own sections picked for it, their subsections) fold there: `z`, or a click or tap on the header. Their fold state is the unread view's own, apart from the list of all chats. What is unread below them still does not fold.
- **Avatars without a picture** in the iPhone app and the desktop GUI: the name's colour runs down into a second colour of the theme, with a light disc behind the initials, in place of a flat colour.

## 0.16.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Names of your own for accounts in the iPhone app and the desktop GUI**: Rename… in the account's menu in the settings, as `r` does in the terminal's accounts dialog. The name shows in the room list and the menus and is kept on this device; an empty name gives back the profile's.

### Fixed

- **Pasting several lines on Windows** sent each line as a message of its own: Windows' terminals hand a paste over as typed keys, each line break an Enter. Keys that follow a line break within a few milliseconds are now one pasted text, which stays in the message box with its line breaks.
- **Number emoji on Windows** (1️⃣ … 9️⃣, 0️⃣) showed as a bare digit, since Windows' terminals draw them from the text font. They show as ❶ … ❾, ⓿ now; copied, they are the emoji again. 🔟 was never affected; #️⃣ and *️⃣ still show bare.

## 0.15.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **To the newest message from anywhere.** In the terminal `Ctrl+End` jumps to the newest message, also from the message box (before, only `G` or `End` with a message selected did). The iPhone app and the desktop GUI show a ↓ button over the conversation while it is scrolled up; on the desktop `Ctrl+End` works too. A draft put back into the message box gives it the focus.
- **A draft per thread in the terminal.** Entering a thread keeps what was written as the room's draft and brings back the thread's own; leaving the thread brings the room's back.
- **The room settings say what each choice means** in the iPhone app and the desktop GUI, as the terminal does. They ask once more only before encryption is turned on, which cannot be undone.

### Fixed

- **`/recover` with the recovery key**, typed into the message box of the iPhone app or the desktop GUI, was sent into the open room as a plain message and kept as a draft on disk. Commands never reach a room now, and a line with the key is never kept. `//text` now sends `/text` there too, as in the terminal.
- **Words from outside are cleaned** before the iPhone app and the desktop GUI show them: a link preview's title and description, reactions, poll questions and answers, a space's name, what a server says and more could carry control characters and bidi overrides.
- **People in the room info** (iPhone app, desktop GUI): Remove and Ban were offered for everyone, you and higher roles included, and the server then refused. Now only what Matrix allows is offered, as in the terminal. Removing asks first, and invited people can be given a role.
- **A message that came unencrypted into an encrypted room** showed no warning on the screens once it was a picture or a poll. Polls also had no menu, reactions, read receipts or thread line.
- **`Alt+↑` and `↓` in the desktop GUI** stopped at the ends of the list and did not skip invitations: pressing twice onto one joined it.
- **Open link** did nothing on the screens for a message whose only link is a mail address. **Select text** was offered for files and not for polls.
- **Drafts of a left room**, and of an account that was signed out, stayed behind. In the terminal they stayed on disk.
- **The theme on an Omarchy or Noctalia desktop.** With no theme chosen, the desktop GUI showed mothrix's colours and saved `theme = "mothrix"`. After that the terminal stopped following Omarchy too. The terminal saved the name of the theme shown in the same way.
- **The desktop GUI's daily look for updates** slipped by however long the computer had slept.
- **LanguageTool**: the desktop GUI kept an old server's findings after the address changed. The terminal used changed dictionaries or proxy only from its next start.
- **Search** listed an earlier search's late answer, for other words or for another place, under the new one (in the terminal too).
- **Settings on the screens**: long messages fold after 8, 15 or 30 lines, as in the terminal. Read receipts are one choice, with three options. A subsection listed with its parent shows the unread mark. "Move up" on a first subsection works.
- **An emoji picked for a thread's message box** sometimes went into the room's hidden box instead.

## 0.14.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Polls with the keyboard.** In the terminal, `b` on a selected poll shows its answers in the strip and `1`-`9` votes (in a poll of several answers each number ticks or unticks one, `Esc` when done); `E` ends your own poll, after asking. Both keys can be changed (`vote`, `end_poll`).

### Fixed

- **Ghost reactions in the terminal**: a count of 21 where there were 2, or a 1 with no emoji, until the message was selected. Emoji such as ❤️, and the 👍️ other apps send, are two columns wide in kitty and Ghostty; the text after them could be written one column off, or over the emoji. The terminal now writes them so that each terminal puts them in place.
- **Unsent text in the iPhone app** (and the desktop GUI) is kept as each chat's draft, also when iOS ends the app in the background; it was gone after the app came back.

## 0.13.1

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

0.13.0 was tagged but never released: its Windows builds failed. What it brings (below) comes with this release.

### Fixed

- **The Windows builds.** The SQLite that came with matrix-sdk 0.20 uses functions of Windows Vista and later, which the compiler of the release builds hides unless told the Windows version; it is now told Windows 10, which Rust needs anyway.

## 0.13.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **matrix-sdk 0.20**, the Matrix library under all of mothrix. With it SQLite gets the fix for RUSTSEC-2026-0459. Where a server has the reset of your identity approved in the browser, the approval now has to come within two minutes (it was ten).
- **The logo, fixed**, everywhere it is shown: the terminal's start screen and notifications, the menu entries, the iPhone app, and the desktop app, which now has it as its icon.
- **The newer emoji** (Unicode 18) in the picker and the `:` search; a few names lost a repeated word ("trumpet").

### Fixed

- **The buttons of a selected message wrap** onto more rows where the window is too narrow for one. Before, the ones that did not fit were left out: on a narrow terminal the reaction bar lost `0 More…`, so no emoji but the nine favourites could be picked there.
- **What is done to a message closes its buttons**: reacting, pinning, opening, forwarding, selecting text and earlier versions now go back to the message box, as copying, deleting, replying and editing did.

## 0.12.0

The terminal client (mothrix) and the desktop GUI (mothrix-gui; on Linux it needs GTK 4 and WebKitGTK 6), each for Linux (x86_64) and Windows (x86_64). All of them update themselves (the terminal: /update, or mothrix update; the GUI: Settings, Update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **The desktop GUI in every release**, for Linux and Windows, as one file (`mothrix-gui-0.12.0-x86_64-linux`, `mothrix-gui-0.12.0-x86_64-windows.exe`). It looks for a new release 20 seconds after starting and once a day (unless updates are off in the config), and Settings offers it under Update; the new one runs from the next start. The Windows build has not been run yet: say how it goes.
- **Your own keys.** Every shortcut, and the letters of the room list, the conversation and the selected message, can get other keys or none: in the settings (**Keys**: `Enter` and the new key, `+` one more, `Backspace` none, `d` the built-in ones back) or under `[keys]` in `config.toml` (`search = "ctrl+s"`, `reply = ["r", "R"]`, `theme = ""`). A key given to one is taken from what had it, and the dialog says so. The help, the message strip and the status bar show the keys as they are.
- **Spelling marks the word being typed.** Once typing pauses (0.7 s), the last word is checked too, with Hunspell alone as with LanguageTool: underlined, and its corrections open with the cursor behind it. Before, a word was only checked after a space.
- **The iPhone app's nsh screens and the desktop GUI do what the terminal does:**
  - Room admin: a member's role and banning from their menu, the banned listed to let back in, and the room's settings (who may join, who reads the history, encryption, each permission's level).
  - Messages: a format button (Aa) for what is selected or the word or line at the cursor; emoji from the picker into the message box, counted among the favourites; Select text, Copy code, Open link and Earlier versions in the message menu; long messages fold, with Show more and Show less.
  - Settings: every preference the terminal has (pictures in chats, long messages, spell checking and its dictionaries, LanguageTool's server, languages and account, the proxy, looking for updates). The desktop follows the theme files other programs keep (the themes folder, Omarchy) while it runs.
  - Accounts: an account's menu lists where its push notifications go and stops one, and resets the identity with the account's password.
  - On the desktop: the message box underlines misspelled words in red and LanguageTool's findings in amber, with their corrections and Ignore in a bar above it; Enter sends, Shift+Enter is a new line. The terminal's shortcuts work there with the keys `[keys]` gives them (`Ctrl+K` finds a room by name, `Alt+↑` `↓` go through the rooms, `Alt+M` and `Alt+E` format and pick an emoji, `Ctrl+T` the next theme, `F2` the settings, …), also while typing; the settings list them.

## 0.11.0

The terminal client for Linux (x86_64) and Windows (x86_64). Both update themselves (/update, or mothrix update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **The room's info beside the conversation.** `Alt+I` (or a click on the room's name above the conversation) opens the open room's info in a panel on the right: topic, people and roles, with everything the room info dialog does, and the room's settings as a second page (`s`, `Esc` back). It follows the room you open and stays open across restarts. `Tab` goes round the room list, the message box and the panel; `Esc` in it gives the keys back. Where the terminal is too narrow for it, the room info is a dialog as before.
- **The room list as wide as you like.** Drag its border with the mouse, or press `Alt+Shift+←` `→`; the panel's border the same way while it has the keys. Both widths are kept (`room_list_width`, `info_panel_width`, and rows in the settings).

## 0.10.2

The terminal client for Linux (x86_64) and Windows (x86_64). Both update themselves (/update, or mothrix update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- **Updating says how far it is.** The status bar shows the megabytes downloaded, then that the new program is tried once, then that it is put in place; `/update` asked again says the same (it said only "The new release is on its way"), and so does `mothrix update`. Where it fails, it says at which step and why: a download that stopped and after how many megabytes, a new program that did not answer within 10 seconds (on Windows an antivirus may hold it that long), or one that ended or said something else instead of its version. This shows from the update after this one: updating to 0.10.2 still goes the old way.

## 0.10.1

The terminal client for Linux (x86_64) and Windows (x86_64). Both update themselves (/update, or mothrix update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **More permissions in the room settings** (`s` in the room info): who may react, delete their own messages, notify everyone with @room, change the room's address, ban or allow servers, and upgrade the room. Changing who may write messages now leaves reacting and deleting one's own messages where they were; each has its own row.

## 0.10.0

The terminal client for Linux (x86_64) and Windows (x86_64). Both update themselves (/update, or mothrix update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Themes another program writes.** Each file in `~/.config/mothrix/themes/` (`NAME.toml`, with the keys of an own theme) is a theme named after it, and mothrix follows changes to it while running. Noctalia can write one with its template for mothrix ([configuration.md](https://github.com/r1sq/mothrix/blob/main/docs/configuration.md#themes-another-program-writes) says how); matugen, wallust or pywal can with their own templates. Choose it once (`Ctrl+T`, `/theme noctalia`).

### Fixed

- Forwarding a picture or file from an encrypted room to a room of an account on another server uploaded it decrypted. It now goes as it is stored, encrypted, and never into an unencrypted room.
- Two role or permission changes made one right after the other could undo the first.
- "Change other settings" no longer also changes who may join, the topic and pins. "New members are" is now "Default role": it is the level of everyone without one of their own, and is only ever put back to member, never raised.
- Lifting a ban needs the right to remove people too, as the server does.
- Pictures that decode to very large images could take gigabytes of memory; they are now decoded two at a time, each within a limit.
- The section manager and the section picker scroll: with many sections, a key could act on a section that was not shown. The picker keeps its section when another device changes them.
- On Windows, characters typed with AltGr (`@`, `|`, `[`, `]`, `€`, …) went missing. With Caps Lock on, the Alt shortcuts typed a capital letter instead.
- In the message box, an emoji with a skin tone (or several joined) moves and deletes as one, and the cursor stays where it belongs.
- Sixel pictures are drawn at the right size again after zooming.
- `/update` installs the newest release, not one it found earlier.
- The menu entry is not written for a program in a folder others may write to.
- A bound key may not take Alt+B, Alt+F or Alt+D (the word keys).
- Smaller: the edit history's scroll, a drag while the terminal shrinks, the composer's title next to "+ format", "People (N)" without the banned.

## 0.9.1

The terminal client for Linux (x86_64) and Windows (x86_64). Both update themselves (/update, or mothrix update). SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

0.8.0 and 0.9.0 were tagged but never released: what they bring comes with this release. Releases no longer carry a `.deb` or the desktop GUI; `just deb` and `dev/gui-build.sh` build them from the source ([install.md](https://github.com/r1sq/mothrix/blob/main/docs/install.md), [desktop.md](https://github.com/r1sq/mothrix/blob/main/docs/desktop.md)). If you installed the `.deb` from an earlier release, the binary updates itself from here on.

### New in 0.9.0

- **On Omarchy, mothrix takes Omarchy's colours.** The theme `omarchy` reads the palette of the theme Omarchy has set (Omarchy 4 and 3), and changes with it while mothrix runs when you pick another theme in Omarchy. Choose it once with `Ctrl+T`, in the settings (`Alt+S`, Theme) or with `/theme omarchy`; a new install on Omarchy starts with it.

### New in 0.8.0

- **Room settings.** `s` in the room info (`i` on a room, `/info`): who may join (only who is invited, who asks and is let in, anyone), who can read the history (members, all of it, since their invitation or since they joined; anyone), turning encryption on (it asks first, since it cannot be turned off), and which role may do what: write, invite, remove, ban, delete others' messages, pin, change the name, topic and picture, change these settings, and the role of new members. `↑` `↓` choose a row, `←` `→` its value, `Enter` sets it. What you may not change is shown, not offered.
- **Roles.** `r` on someone in the room info: member, moderator or admin. mothrix says when a change cannot be taken back (giving someone your own level, lowering yourself).
- **Letting banned people back.** The room info lists them at the end; `u` lifts the ban.
- **Edit history.** `h` on an edited message shows how it was sent and each edit, with their times.

### Changed in 0.8.0

- The conversation says what a change to the room was ("set who may join: anyone", "changed roles or permissions") instead of the event's name.

## 0.9.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **On Omarchy, mothrix takes Omarchy's colours.** The theme `omarchy` reads the palette of the theme Omarchy has set (Omarchy 4 and 3), and changes with it while mothrix runs when you pick another theme in Omarchy. Choose it once with `Ctrl+T`, in the settings (`Alt+S`, Theme) or with `/theme omarchy`; a new install on Omarchy starts with it.

## 0.8.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Room settings.** `s` in the room info (`i` on a room, `/info`): who may join (only who is invited, who asks and is let in, anyone), who can read the history (members, all of it, since their invitation or since they joined; anyone), turning encryption on (it asks first, since it cannot be turned off), and which role may do what: write, invite, remove, ban, delete others' messages, pin, change the name, topic and picture, change these settings, and the role of new members. `↑` `↓` choose a row, `←` `→` its value, `Enter` sets it. What you may not change is shown, not offered.
- **Roles.** `r` on someone in the room info: member, moderator or admin. mothrix says when a change cannot be taken back (giving someone your own level, lowering yourself).
- **Letting banned people back.** The room info lists them at the end; `u` lifts the ban.
- **Edit history.** `h` on an edited message shows how it was sent and each edit, with their times.

### Changed

- The conversation says what a change to the room was ("set who may join: anyone", "changed roles or permissions") instead of the event's name.

## 0.7.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Spelling languages in the settings.** `Alt+S`, *Spelling languages*: a list of the installed dictionaries and those mothrix can download (German, English, Spanish, Italian, Dutch, Polish, Portuguese, Danish). `Space` ticks one and the spell check takes it at once; `d` downloads it, as does ticking one that is not installed. For other languages the list says which system package to install (named like `hunspell-fr`). `spell_languages` in the config file still works and is what the list writes.
- **Read receipts as a number.** In the settings, *Read receipts* now goes through names, how many, and hidden: "✓ read by 50 people" is one line, however large the room. The desktop and the iPhone app have a switch for it (`read_receipts_count` in the config file).

### Fixed

- **A chosen language without a dictionary is named.** It was left out without a word, so everything written in it was underlined. It is now named in the status bar at the start, in the settings and by `mothrix dictionary`, each with how to get it.

## 0.6.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Copying part of a message.** Drag over the conversation: what you pass over is marked and copied when you let go, within the conversation only (`Shift` with the mouse still makes the terminal's own selection). A double-click on a word of a message copies that word. With keys, `v` on the selected message shows its text with a cursor: the arrows move it (`Ctrl` by words), `Shift` with them marks, and `Enter` copies what is marked, or the word at the cursor.
- **The Linux binary shows up among the desktop's applications.** It puts its menu entry, its icon and its man page into `~/.local/share` when it starts, as the `.deb` does into `/usr/share`; the entry starts the program where it is. A `mothrix.desktop` of your own there is left alone.

### Changed

- **Shortcuts on `Alt` and a letter instead of F keys:** `Alt+H` help, `Alt+S` settings, `Alt+A` one account or all, `Alt+U` only unread chats, `Alt+E` emoji picker, `Alt+M` format menu. `F1` to `F6` still work as before. A key of your own in the config's `[keys]` that is now one of these is named in the status bar at the start.
- A click on a message's text selects it when the button is let go (so that a press can begin a drag); links and buttons still act at once.

## 0.5.4

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Moving and deleting by words while typing.** `Ctrl+←` and `Ctrl+→` jump a word back or on, `Ctrl+Backspace` deletes the word before the cursor and `Ctrl+Delete` the one after it, in the message box and in every text field of a dialog. `Alt` works with them too (and `Alt+B`, `Alt+F`, `Alt+D`, as terminals on macOS send them). A word is letters and digits, or a run of other marks such as `://`; `Ctrl+W` still deletes back to the last space, as in a shell.

## 0.5.3

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Fixed

- **Notifications say who wrote and what, as 0.5.2 said they would.** They still said only "New message": a room's unread count reaches mothrix a moment before the message itself, and the notification was made at the count. It now waits for the message, up to three seconds; one that does not come in that time (not decrypted yet, a thread's) is announced without its words, and a room read meanwhile is not announced at all.

## 0.5.2

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64), and the desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager, and the GUI does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Notifications say who wrote and what.** On the desktop a notification was the room's name and "New message". Now it is "Name: the message's first line" in a room and the line alone in a direct chat, in the terminal client and the GUI. The new setting "Notifications show" (`notification_text`) brings back the room alone, for a screen others look at. A message that cannot be read yet (not decrypted, a thread's) is still only announced.
- **The unread view is kept.** Whether only unread chats are listed is remembered over a restart (`unread_only`), in the terminal, the GUI and the iPhone app.
- **Your own order in the app's screens.** "Your own order" is among the orders of chats in the settings, and a room's menu moves it up or down in your own sections ("Order by hand" turns the order on), on the iPhone and in the GUI.

### Changed

- **Messages under one name.** Whether a message goes on under the name above it is decided in one place: by the same person, within five minutes, and the one above an ordinary message. In the terminal the message after a poll or a deleted one shows its name again; on the iPhone's classic screens a reply no longer does.
- Putting a room into one of your own sections switches rooms and people to the mixed list only when the room really went there, not when the list of sections opens.
- After `z` folded a section the cursor is on its header, and `↓` goes to the first room below it.
- In the GUI a notice goes by itself after six seconds, as on the iPhone (a click sooner).

### Fixed

- **Shift+↑ and Shift+↓ on a section's header** moved a room the cursor was not on, or switched the order of chats (0.5.1). Every key that is about a room now says to move to a room first.
- **"Joins and leaves" in the app's screens.** Switched off, the lines were still shown on the iPhone and in the GUI.
- In the app's screens' unread view a tap on a section's header folded it without anything to see; nothing folds there now, as in the terminal.
- A room's info page on the iPhone and in the GUI could show what was said about the room looked at before.
- Pictures switched off stayed in the open conversation until another room was opened (iPhone, GUI).
- The GUI shows the settings when a new recovery key is made; it was made and not shown.
- Two switches pressed quickly in the app's settings could undo each other: a screen sent all settings back, now the one that changed.
- A pin or "low priority" shows at once in the app's screens, not when the server has answered.

## 0.5.1

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager. The desktop GUI for Linux (mothrix-gui, x86_64; needs GTK 4 and WebKitGTK 6) is new and does not update itself. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **Your own order for the rooms of your sections.** `<` and `>` (or Shift+↑ and Shift+↓) move the room under the cursor up or down among the rooms of its section. The first press turns the new sort order "own" on (`s` goes through it too): your own sections then list their rooms as you ordered them, the other sections by recent activity. The order goes with the account to your other devices.
- **Sections by keyboard.** `z` leaves the cursor on the header of the section it folded, where `z` or Enter unfolds it again; before, only `Z` (all of them) or the mouse brought it back. `J` and `K` go to the next and the previous section's header.
- **Finding a room by name looks through all chats.** Ctrl+K and `/` find a room also when the unread view or a single account's list does not show it; Esc brings the list back as it was.
- **The desktop GUI for Linux is among the release's files** (`mothrix-gui-0.5.1-x86_64-linux`): one file to make executable and start, with the terminal client's accounts and settings (not both at once for one account). It is new and was tried only in a container, not yet on a real desktop.

### Fixed

- **A setting's note is read whole.** In the settings, the note under the rows wraps to the dialog's width; the one of "Link previews" ended at the dialog's edge, before what it warns of (#1).
- Rooms of two accounts in one of your sections keep their places among each other when an account tells what it stores.

## 0.5.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### Security

A third review of the whole source.

- **A message that came unencrypted into an encrypted room says so.** It gets a line of its own, "not encrypted" or "sender not verified". A poll's votes read from the server count in an encrypted room only where they came encrypted.
- **A reply is a reply only to a message that is there.** Anyone could begin a message with a quote in another person's name and have it shown as a reply to them. Now such a quote shows as a reply only where the quoted message is among what is loaded; any other stays its sender's text.
- **`/reset-identity` keeps the account it was asked for.** A notification clicked while its password prompt was open could send the password to another account's server.
- **A verification that comes up by itself** takes no click on Accept or "They match" at first, as it already took no key.
- **The settings follow the cursor** on a low terminal. At 80x24 the last rows (Proxy, Updates) could be changed without being seen.
- **Clicks land where things are drawn:** reactions, `[copy]` and `+N` when a reaction holds control characters, the section manager's buttons on a narrow screen (a click on rename deleted), the suggestion popup's frame.
- A message of some thousand nested HTML tags no longer ends mothrix, and one of very many unclosed backticks no longer holds it up.
- Searching asks the server only about rooms known not to be encrypted, also for all chats.
- A display name is one line of at most 64 characters wherever it is shown.
- A typed web address with a user in front (`user@site`) is no link.
- A section name an account stores is held to the rules for typed ones (one called INVITES put its rooms under that title).
- An avatar is fetched only as the server's thumbnail.
- A pasted path into a hidden folder stays text and attaches no file.
- curve25519-dalek 5.1.0 (RUSTSEC-2026-0620).

### Fixed

- **A command about another account's room reaches that account,** or is dropped with a notice when the account is gone; it no longer goes to the first one.
- A mothrix started with `--profile` saves only its own accounts' drafts.
- The section manager renames the section it was asked about, wherever another device moved it meanwhile.
- `//me` is a message that begins with `/me`, and no emote.
- "Stopped typing" goes to the account that was told you were typing when the next room is another account's.
- A reply quotes the beginning of a long message, not all of it twice; a forwarded message names its sender in one line.
- An edited poll counts its answers for what it asks now.
- A sticker's picture is shown.
- An update installs where the folder takes no hard links.
- `mothrix logout --profile NAME` removes an account called `Work` or `my.acct` where it did not start; a profile's name cannot begin like a room id.
- Alt+`]` cannot be bound (kitty's clicked notification begins with it).
- `--room` takes the room of that name, else the only one whose name contains it, never the first of several; `--say keys:` sends nothing.

### iPhone

- **New screens.** The room list, conversations, room info, search and settings are drawn anew, with each room's newest message and its time in the list, pictures in conversations, and your own picture and a room's to set.
- A notification's Reply and "Mark as read" act only on a notification the app itself showed.
- A photo you pick is sent without its position.
- Other people's names, words and file names are shown without control characters and without what turns the direction of writing.
- A text that was not sent comes back to its own conversation's box, added to what is typed there.
- The app is smaller: its three parts share one copy of the Rust side.

### Desktop

- A desktop GUI for Linux, from the iPhone's screens in one window, is in the source (`docs/desktop.md`). No release carries it yet.

## 0.4.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

### New

- **The unread view can keep rooms you always want to see.** Pinned rooms (settings, "Unread view") and own sections you mark (`u` in the sections dialog, `G`, or a click on "○ in unread") stay listed in it, read or not, each under its header above what else is unread. A marked section brings its subsections. This is kept on each device, in `config.toml` (`unread_pinned`, `unread_sections`). In the iPhone app: "pinned rooms in the unread view" in the menu, and the `[x]` before a section.

### Fixed

- **Replies show as replies in the IServ messenger.** A reply now carries the quote of the message it answers in front, as IServ's own replies do; other clients, mothrix too, take the quote off again, so nothing changes on their screens.

### iPhone

- The app no longer gets ended by iOS in the background: it stops syncing and lets go of its store while it is not in front, and starts again when it is.
- Replies show as replies in IServ, and the unread view can keep pinned rooms and marked sections, as in the terminal.

## 0.3.1

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

**Updating from 0.2.0:** after `/update`, 0.2.0 starts itself again as 0.2.0 (a mistake in its restart). Quit and start mothrix once more and you are on 0.3.1.

### Security

A second review of the whole source, and of the first one's fixes.

- **Links are read as your browser reads them.** A link's site is the one the browser would go to, and a link whose text looks like an address shows where it really leads when the two differ. An address with a backslash or without a site is not a link and is not opened. Clicking a link after emoji or other wide characters opens that link, not its neighbour.
- **What you open is what it says it is.** An audio message that is not sound is only saved, sound is played without letting it name playlists or other files, and SVG pictures are not opened by themselves.
- **Proxies:** a mistake in the proxy setting stops the update check, dictionary downloads and LanguageTool instead of letting them go out directly. The `*_PROXY` environment variables each take what they are for, `NO_PROXY` counts, and SOCKS proxies (`socks5://`, `socks://`) work. The proxy's address no longer appears in the log.
- **Link previews** are fetched only for the room you have open, by that room's account, and never in encrypted rooms.
- **Searching all chats** no longer shows the server's hits for encrypted rooms.
- Forwarding a file without a caption no longer passes on the HTML it came with.
- `/reset-identity` opens only an `https://` page.
- A picture that would take more memory than allowed to decode is not decoded.
- A mention's link can no longer be bent by a strange user id.
- `mothrix pushers` and the other command-line modes take control characters out of what servers and people wrote.
- LanguageTool without `https://` is only allowed for addresses on this machine or your local network.
- A command typed after a space is not sent to LanguageTool and does not tell the room you are typing.

### New

- **`--snapshot`**, **`--room`**, **`--say`** and **`--size`** are in the help and the man page, as is `mothrix update`. `--say` now needs `--room`, so a message cannot land in the first room of the list.
- `config.toml` kept as a link (in your dotfiles) is written through the link, and in place where its folder takes no new files. A save that fails says so.

### Fixed

- **`/file` sends again** when another file in the folder starts with the same name (Enter took the suggestion instead), and sends a file with ` | ` in its name instead of cutting it into a path and a caption.
- **Invitations are never joined by themselves:** at a start with no key pressed, the room open last time or one a command asked for only asks. The keys for the next room pass over invitations, and the question goes away with any other key or after a minute.
- **What you write goes where you wrote it.** Messages, files, voice messages, polls and pasted pictures go only into the room and thread they were written in. When that conversation is no longer open, the text comes back into the message box instead of being sent elsewhere.
- **Nothing you type is lost:** Enter with no room open keeps the text (it goes into the room you open next), an edit keeps the draft's mentions and what it answers, and a reply begun during an edit ends the edit.
- **Verification:** the emoji wrap to the terminal's width, "They match" is offered only when all seven are on the screen, and a dialog the terminal has no room for takes only Esc and says so.
- **Polls** that ended show as ended also when reading them failed once; a reading that failed or was cut off is tried again, and votes go out in the order you made them.
- **Sections:** changes made on two devices no longer undo each other, and a signed-out account's rooms leave the sections.
- **Accounts:** a damaged session file no longer means its keys are deleted (`mothrix logout --profile NAME` removes it), an account that does not start no longer keeps its lock, and a sign-in that fails after the server took it signs the device out again.
- **Updates:** the check for a new release no longer runs into GitHub's limit of 60 questions an hour for an address, so it works behind a shared connection (a school's, a company's). Installing writes the new program under a name of its own, cleans up what a crash left, and does not wait for a new program that hangs.
- SIGINT and SIGQUIT (`kill -INT`, a script that started mothrix) end it as `q` does, with drafts saved.
- Text pasted while typing the room list's filter goes into the filter.
- A crash after a spelling suggestion went stale is gone.
- F1, Ctrl+C and Alt+Enter cannot be bound to something else by mistake.
- `/upload` is refused among the pinned messages, as `/file` is.
- Tabs in messages show as spaces; long messages with spelling marks or unclosed `*` and `` ` `` draw quickly.
- The forward dialog keeps the room you picked when the list changes.
- Looking at the pinned messages no longer marks the room read; a message with a date in the future no longer stops read receipts.
- A broken dictionary is named, and the others still check.
- The clipboard and starting a verification no longer hold up sending.
- The help lists every command.
- The `.deb`'s folders can be entered by everyone and it asks for the glibc its binary needs (2.35).

### iPhone

- A message that cannot be read no longer takes its conversation along.
- A photo, a file, a recording or a poll goes into the room and thread it was begun in, or nowhere. The share extension sends only when everything is read, and sends a file as a file.
- Ending a poll and removing a section ask first.
- An invitation's notification no longer offers Reply, and "join" joins at once.
- An account that did not start can be removed; when its store does not open it is signed out with its token alone, and the app says when the server could not be told.
- A file that is not opened is offered to the share sheet instead of staying on "fetching".
- The recovery key is copied for this device only, and for two minutes.
- "Not sent" shows while the app is open.

## 0.3.0

The terminal client for Linux (binary and .deb, x86_64) and Windows (x86_64). The binary and the .exe update themselves (/update, or mothrix update); the .deb leaves that to your package manager. SHA256SUMS lists the files' checksums; release.json is the same list, signed. The iPhone app is on TestFlight.

**Updating from 0.2.0:** after `/update`, 0.2.0 starts itself again as 0.2.0 (a mistake in its restart). Quit and start mothrix once more and you are on 0.3.0. From 0.3.0 on the restart is right.

### Security

This release follows a review of the whole source. Update if you are in rooms with people you do not know.

- **Text from other people can no longer control your terminal.** A room name, a message or a link preview could carry escape sequences, enough to write your clipboard.
- **Windows: a link in a message could run a command** when opened. Links are now handed to the desktop without going through the shell.
- **Your keys on disk are locked.** A new sign-in encrypts the account's store with a passphrase kept in your system's keyring (GNOME Keyring, KWallet, the macOS Keychain, the Windows Credential Manager). Without a keyring mothrix says so and works as before. An account signed in with an earlier version stays as it is until you sign out and in again.
- **Files are yours alone.** Account, data and cache folders can only be entered by you, and attachments you opened are deleted after a day.
- **"Open attachment" opens pictures, sound, video and documents.** Anything else (programs, scripts, web pages) is only saved, and mothrix says where. A picture is saved under the ending its content calls for, whatever its name claimed.
- **A link with a name shows where it leads:** `the menu (food.example)`.
- A forwarded message no longer carries HTML you never saw; a mention can no longer smuggle HTML from someone's display name into your message.
- A poll is ended by its author only. No link previews in encrypted rooms.
- Hostile pictures (a few kilobytes claiming to be enormous) can no longer use up your memory.
- LanguageTool addresses without `https://` are now encrypted unless they are local.

### New

- **Forwarding** to a room of another of your accounts uploads the file there, and says who wrote the message.
- **`//`** starts a message that begins with a slash; text that is no command stays in the message box instead of being thrown away.
- **Invitations ask first:** opening one says what it is, opening it again joins.
- Editing an earlier message keeps what you were writing and brings it back.
- A draft keeps who you mentioned and what you were replying to when you change rooms.
- A verification request, or a room you asked to join, no longer takes the keys of a message you are in the middle of writing.
- One verification at a time across accounts.
- `just audit` checks the dependencies against known advisories.

### Fixed

- Crashes on low or shrunk terminals, in search on a narrow terminal, and in the section manager.
- Sections no longer write back and forth between two devices; moving a section on one device moves it on the other.
- A `config.toml` with a mistake is reported and left alone, not replaced by the defaults.
- `mothrix logout` refuses while another mothrix runs with the account; a failed sign-in no longer leaves the account unlocked for a second instance.
- Kick and ban mean the person you were asked about, also when the list changed meanwhile.
- "Message" and "Verify" in a room's info use that room's account.
- Typing notices go to the right room; a slow server no longer holds up sending.
- Lines with ❤️ and similar signs are no longer cut off at their end.
- Typing no longer lays out the whole conversation again, which made long histories sluggish.
- Closing the terminal window or `kill` ends mothrix cleanly, with drafts saved.
- Updates: a new release is started once before it replaces the old one, so one that does not run on your system is never installed.
- An account added while mothrix runs no longer notifies for every unread room; a room only marked unread does not notify.
- ":D" before Enter sends the message instead of inserting an emoji (Tab still completes).

### iPhone

- A reply from a notification goes into its thread, and through the running app when it is open.
- The store is encrypted with a passphrase in the Keychain (for accounts that sign in from now on), protected until first unlock, and kept out of backups.
- The number on the app's icon follows new messages while the app is not running.
- A picked photo goes to the chat it was picked in.
- Signing out asks first.

## 0.2.0 and 0.1.0

The first releases; their pages say only what the files are.
