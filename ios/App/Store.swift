// SPDX-License-Identifier: MPL-2.0
//
// The app's side of mothrix-ffi: starts the accounts in Rust, keeps what
// of its events the app itself needs (push, the icon's number, the share
// extension's rooms, the theme while starting) and hands every event to
// the nsh screens (`NshHost.swift`), whose actions it passes on. All
// decisions are Rust's (`view.rs`); this only stores and asks.

import Foundation
import SwiftUI
import UserNotifications
import UIKit

/// The folder the app and its notification extension share.
let appGroup = "group.de.tmrk.mothrix"

/// Where the homeserver sends pushes for this app (Sygnal), and which of
/// Sygnal's apps: builds from Xcode push through Apple's sandbox.
let pushGateway = "https://push.tmrk.de/_matrix/push/v1/notify"
#if DEBUG
let pushAppId = "de.tmrk.mothrix.dev"
#else
let pushAppId = "de.tmrk.mothrix"
#endif

func sharedFolder() -> URL {
    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup)
        ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
}

/// A file for sending, put where Rust keeps what an app hands over
/// (`folders::uploads`: `cache/uploads` of the shared folder, each file in
/// a folder of its own), without reading it into memory: moved there (a
/// copy the app was given) or copied. Rust removes the folder once the
/// file is with its send queue, and all of them at the next start. Nil
/// when it could not be put there. The name is only its last part, as
/// Rust's `keep_upload` takes one.
func keptForUpload(_ file: URL, moving: Bool) -> URL? {
    let files = FileManager.default
    let last = file.lastPathComponent.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? ""
    var name = String(last.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) })
    while name.hasPrefix(".") { name.removeFirst() }
    if name.isEmpty { name = "file" }
    let folder = sharedFolder()
        .appendingPathComponent("cache", isDirectory: true)
        .appendingPathComponent("uploads", isDirectory: true)
        .appendingPathComponent(UUID().uuidString, isDirectory: true)
    let kept = folder.appendingPathComponent(name)
    do {
        // The user's only, as Rust makes them (`folders::private_dir`).
        try files.createDirectory(at: folder, withIntermediateDirectories: true,
                                  attributes: [.posixPermissions: 0o700])
        if moving {
            try files.moveItem(at: file, to: kept)
        } else {
            try files.copyItem(at: file, to: kept)
        }
        try? files.setAttributes([.posixPermissions: 0o600], ofItemAtPath: kept.path)
        return kept
    } catch {
        try? files.removeItem(at: folder)
        return nil
    }
}

/// The shared folder's files can be read from the first unlock after the
/// phone started (not before; the notification extension reads the store
/// while the phone is locked, so not "only while unlocked"): new files
/// take this from their folder. What holds the accounts, their keys and
/// fetched attachments stays out of backups: restored onto another phone
/// it would be this device a second time. So do the logs (they name
/// rooms and people), and what the app keeps of its own (`OnThisPhone`).
func protectSharedFolder() {
    let files = FileManager.default
    let root = sharedFolder()
    let afterFirstUnlock: [FileAttributeKey: Any] =
        [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
    // Rust's folders (`folders.rs`): made here if this is the first start.
    for folder in [root] + ["config", "data", "cache"].map({ root.appendingPathComponent($0, isDirectory: true) }) {
        try? files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: afterFirstUnlock)
        try? files.setAttributes(afterFirstUnlock, ofItemAtPath: folder.path)
    }
    for name in ["data", "cache"] {
        var folder = root.appendingPathComponent(name, isDirectory: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
    }
    _ = OnThisPhone.folder()
    // Rust writes its logs into the shared folder itself and only ever
    // appends to them, so a mark on the file stays. They are made here
    // where they are not there yet: one that an extension makes later
    // would go unmarked until the next start.
    for part in logParts {
        var log = root.appendingPathComponent("mothrix-\(part).log")
        if !files.fileExists(atPath: log.path) {
            files.createFile(atPath: log.path, contents: nil, attributes: afterFirstUnlock)
        }
        OnThisPhone.leaveOutOfBackups(&log)
    }
}

/// Who writes a log into the shared folder (`mothrix-<part>.log`): the
/// app, the notification extension, a notification's action, the share
/// extension.
private let logParts = ["app", "nse", "action", "share"]

/// Hands Rust's events to the nsh screens, as the JSON Rust wrote, and
/// to the store what it keeps of them. Decoding happens here, on Rust's
/// thread, in order; only the result goes to the main thread.
final class EventSink: Listener, @unchecked Sendable {
    weak var store: Store?

    func onEvent(json: String) {
        let decoded = Result { try JSONDecoder.mothrix.decode(MothrixEvent.self, from: Data(json.utf8)) }
        DispatchQueue.main.async { [weak self] in
            NshBridge.shared.forward(json)
            guard let store = self?.store else { return }
            switch decoded {
            case .success(let event): store.handle(event)
            case .failure(let error): store.couldNotRead(error)
            }
        }
    }
}

/// A conversation: a room (its key) and the thread shown in it, if one is.
struct Conversation: Equatable {
    var room: String?
    var thread: String?
}

@MainActor
final class Store: ObservableObject {
    @Published var accounts: [Account] = []
    @Published var rooms: [RoomEntry] = []
    /// The conversation shown: what is picked or recorded goes there.
    @Published var openRoom: String?
    @Published var thread: String?
    @Published var theme: Palette = .fallback
    @Published var prefs: Prefs?
    /// A file to show in Quick Look (the screens' `openFile`).
    @Published var mediaFile: URL?
    @Published var started = false
    /// Why mothrix did not start, if it did not (it stays on the start
    /// screen).
    @Published var startProblem: String?
    /// The push token, once iOS gave it (base64).
    private var pushToken: String?
    private var mothrix: Mothrix?
    private let sink = EventSink()

    func start() {
        guard mothrix == nil else { return }
        sink.store = self
        protectSharedFolder()
        forgetClassicScreens()
        // Recordings of the last run: nothing is sending them any more.
        VoiceRecorder.tidy(olderThan: 0)
        // The log written for the share sheet in the last run.
        try? FileManager.default.removeItem(at: Store.logToSend)
        StoreKey.handOver()
        do {
            mothrix = try Mothrix(folder: sharedFolder().path, listener: sink)
            startProblem = nil
        } catch {
            startProblem = "mothrix could not start: \(error)"
        }
    }

    /// What the SwiftUI screens of mothrix 0.4 to 0.17 kept: their drafts
    /// (the nsh screens' are Rust's) and the switch back to them.
    private func forgetClassicScreens() {
        try? FileManager.default.removeItem(at: OnThisPhone.file("drafts.json"))
        UserDefaults(suiteName: appGroup)?.removeObject(forKey: "drafts")
        UserDefaults.standard.removeObject(forKey: "classicUI")
    }

    /// Something the app itself has to say (Rust's notices come as its
    /// events): handed to the screens as Rust would have sent it.
    func tell(_ text: String) {
        guard let data = try? JSONSerialization.data(withJSONObject: ["type": "notice", "text": text]),
              let json = String(data: data, encoding: .utf8)
        else { return }
        NshBridge.shared.forward(json)
    }

    func couldNotRead(_ error: Error) {
        print("mothrix: an event could not be read: \(error)")
        #if DEBUG
        tell("event not understood: \(error)")
        #endif
    }

    func handle(_ event: MothrixEvent) {
        switch event {
        case .snapshot(let snapshot):
            accounts = snapshot.accounts
            rooms = snapshot.rooms
            openRoom = snapshot.openRoom
            thread = snapshot.thread
            theme = snapshot.settings.theme
            prefs = snapshot.settings.prefs
            started = true
            pushFollowsPrefs()
            registerPush()
            openWantedReminder()
        case .accounts(let list):
            let added = list.count > accounts.count
            accounts = list
            if added { registerPush() }
        case .rooms(let list):
            rooms = list
            notificationsFollowRooms()
            openWantedReminder()
        case .opened(let room, let thread):
            openRoom = room
            self.thread = thread
            if let room { Self.clearNotifications(of: [room]) }
        case .settings(let settings):
            theme = settings.theme
            prefs = settings.prefs
            pushFollowsPrefs()
        case .reminderAlarms(let alarms):
            Alarms.follow(alarms)
        case .other: break  // The screens show it.
        }
    }

    /// The reminder whose notification was tapped, until its room is
    /// listed (the app may just have been started by the tap).
    private var reminderWanted: (room: String, event: String)?

    /// A reminder's notification was tapped: its message opens, as from
    /// the list of reminders.
    func openReminder(room: String, event: String) {
        reminderWanted = (room, event)
        openWantedReminder()
    }

    private func openWantedReminder() {
        guard started, let wanted = reminderWanted,
              rooms.contains(where: { $0.id == wanted.room })
        else { return }
        reminderWanted = nil
        act("open_reminder", ["room": wanted.room, "event_id": wanted.event])
    }

    // What the user does.

    /// The conversation shown now.
    var conversation: Conversation { Conversation(room: openRoom, thread: thread) }

    /// Something the user did through the app's own parts (a picker, the
    /// recorder, push). `place`: the conversation this was begun in (a
    /// picker or a recording takes its time, and another chat may be
    /// shown by now); without, the one shown now. Rust is told it with
    /// every action and decides which it binds: what goes into the
    /// conversation is not sent into another it opened meanwhile.
    func act(_ type: String, _ fields: [String: Any] = [:], in place: Conversation? = nil) {
        var action = fields
        action["type"] = type
        let place = place ?? conversation
        if let room = place.room {
            action["in_room"] = room
            // Left out: the room itself, no thread of it.
            if let thread = place.thread { action["in_thread"] = thread }
        }
        guard let data = try? JSONSerialization.data(withJSONObject: action),
              let json = String(data: data, encoding: .utf8)
        else { return }
        act(json: json)
    }

    /// A recorded voice message (a file of the app's), into the open room.
    func sendVoice(_ file: URL, durationMs: UInt64, waveform: [Float], in place: Conversation? = nil) {
        act("send_voice", ["path": file.path, "duration_ms": durationMs, "waveform": waveform], in: place)
    }

    func sendPicture(_ data: Data, name: String, caption: String = "", in place: Conversation? = nil) {
        sendFile(data, name: name, caption: caption, in: place)
    }

    /// A file that lies where Rust keeps what is handed over for sending
    /// (`keptForUpload`), by its path: a picked file or film is never read
    /// into memory here. Rust deletes it.
    func sendFile(at file: URL, caption: String = "", in place: Conversation? = nil) {
        let caption = caption.trimmingCharacters(in: .whitespacesAndNewlines)
        act("upload_path", ["path": file.path,
                            "caption": caption.isEmpty ? NSNull() : caption], in: place)
    }

    /// What was made in memory anyway (a photo drawn anew as JPEG), under
    /// the name given.
    func sendFile(_ data: Data, name: String, caption: String = "", in place: Conversation? = nil) {
        let caption = caption.trimmingCharacters(in: .whitespacesAndNewlines)
        act("upload", ["name": name, "data": data.base64EncodedString(),
                       "caption": caption.isEmpty ? NSNull() : caption], in: place)
    }

    func focus(_ focused: Bool) { mothrix?.focus(focused: focused) }

    /// Everything there is to show, as a `snapshot` event.
    func refresh() { mothrix?.refresh() }

    /// An action the nsh screens made, as JSON: they name the room and
    /// thread themselves.
    func act(json: String) {
        do {
            try mothrix?.act(json: json)
        } catch {
            tell("\(error)")
        }
    }

    /// The app went to the background: Rust stops every account's sync and
    /// what else looks into the store, so that nothing holds the store it
    /// shares with the notification extension when iOS suspends the app
    /// (iOS ends an app that holds a lock on a file there, 0xdead10cc).
    /// iOS is asked for the time that takes. Back in the front,
    /// `focus(true)` starts the sync again.
    func pause() {
        guard let mothrix else { return }
        let app = UIApplication.shared
        var task = UIBackgroundTaskIdentifier.invalid
        let end = {
            if task != .invalid {
                app.endBackgroundTask(task)
                task = .invalid
            }
        }
        task = app.beginBackgroundTask(withName: "pause", expirationHandler: end)
        // Rust waits for the accounts (a few seconds at most): not here.
        DispatchQueue.global(qos: .userInitiated).async {
            mothrix.pause()
            DispatchQueue.main.async(execute: end)
        }
    }
    func openFromNotification(_ room: String) { mothrix?.openFromNotification(room: room) }

    /// iOS gave the app its push token: every account's homeserver gets
    /// it (again: tokens can change, and new accounts need it too). Sygnal
    /// wants it as base64 (it makes hex of it for Apple itself).
    func setPushToken(_ token: Data) {
        pushToken = token.base64EncodedString()
        registerPush()
    }

    /// What the "notifications" switch was when iOS was last told.
    private var pushesOn: Bool?

    /// The "notifications" switch: off, iOS is told to deliver this app no
    /// pushes (the homeservers keep their pushers and go on sending; they
    /// just do not arrive), on again, it registers anew and the token goes
    /// to the homeservers again. While it is on from the start nothing is
    /// done here: the app's delegate registers once notifications are
    /// allowed.
    private func pushFollowsPrefs() {
        guard let on = prefs?.notifications, on != pushesOn else { return }
        let before = pushesOn
        pushesOn = on
        if !on {
            UIApplication.shared.unregisterForRemoteNotifications()
        } else if before != nil {
            UIApplication.shared.registerForRemoteNotifications()
        }
    }

    private func registerPush() {
        guard let token = pushToken else { return }
        let lang = Locale.current.language.languageCode?.identifier ?? "en"
        for index in accounts.indices {
            act("register_push", [
                "account": index, "token": token, "app_id": pushAppId,
                "gateway": pushGateway, "device": UIDevice.current.name, "lang": lang,
            ])
        }
    }

    /// Which mothrix this is: the version (with the commit for a build
    /// that is not a release) and the app's build number.
    var versionText: String {
        "\(mothrixVersion()), build \(Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") ?? "")"
    }

    /// The logs of the app and its extensions in one file to send: the last
    /// part of each (they only grow), newest at the end. Read and written
    /// off the main thread.
    func logFile() async -> URL? {
        let head = "mothrix \(versionText), iOS \(UIDevice.current.systemVersion)\n"
        return await Task.detached(priority: .utility) { Store.writeLog(head: head) }.value
    }

    /// Where the log to send is written: it stays after the share sheet,
    /// and goes at the next start.
    nonisolated private static var logToSend: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("mothrix-log.txt")
    }

    nonisolated private static func writeLog(head: String) -> URL? {
        let folder = sharedFolder()
        var all = head
        for part in logParts {
            guard let tail = lastPart(of: folder.appendingPathComponent("mothrix-\(part).log"), bytes: 400_000)
            else { continue }
            all += "\n===== mothrix-\(part).log =====\n" + String(decoding: tail, as: UTF8.self)
        }
        let file = logToSend
        return (try? all.write(to: file, atomically: true, encoding: .utf8)) != nil ? file : nil
    }

    /// The end of a file, without reading what is before it.
    nonisolated private static func lastPart(of file: URL, bytes: UInt64) -> Data? {
        guard let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        guard let size = try? handle.seekToEnd(),
              (try? handle.seek(toOffset: size > bytes ? size - bytes : 0)) != nil
        else { return nil }
        return try? handle.readToEnd()
    }

    private var badge = -1
    private var badgeCounts: [String: Int]? = nil
    /// The rooms that had something new when they were last listed.
    private var hadNew = Set<String>()

    /// The app icon's number follows the rooms, and notifications of
    /// rooms that had something new and have nothing new any more (read
    /// here, or on another device) go. Not those of every room without
    /// anything new: the list can be behind a push that just came, and
    /// would take its notification away again.
    private func notificationsFollowRooms() {
        showBadge(again: false)
        let nowNew = Set(rooms.filter { $0.unread > 0 || $0.mentions > 0 }.map(\.id))
        Self.clearNotifications(of: hadNew.subtracting(nowNew))
        hadNew = nowNew
        writeShareList()
    }

    /// The app icon's number: what Rust says each account counts for
    /// (`ClientState::badge`: rooms with something new and invitations,
    /// as Synapse counts for pushes, so that the number does not change
    /// when the app opens or goes; muted ones left out), summed. Rust
    /// tells the accounts before the rooms they were counted from.
    /// `again`: also when it is what the app said last: a push that came
    /// while the app was away or in front left its server's count behind
    /// (`Badge.heard`), for a message read since.
    func showBadge(again: Bool) {
        // Before the first list there is nothing to count.
        guard started else { return }
        // Per account, where the notification extension finds them: it
        // goes on from these while the app does not run (`Badge`).
        var perAccount: [String: Int] = [:]
        for account in accounts {
            perAccount[account.profile] = account.badge
        }
        if again || perAccount != badgeCounts {
            badgeCounts = perAccount
            badge = Badge.know(perAccount)
            UNUserNotificationCenter.current().setBadgeCount(badge)
        }
    }

    private var shareList = Data()

    /// The rooms (and colours) for the share extension, which does not sync
    /// itself: `share-rooms.json` among what stays on this phone
    /// (`OnThisPhone`), when it changed. It was in the shared folder
    /// itself once, where backups took it: that one goes.
    private func writeShareList() {
        let list: [String: Any] = [
            // What something can be sent to: no invitations, no spaces.
            "rooms": rooms.filter { !$0.isInvite && !$0.isSpace }.map { room in
                [
                    "id": room.id, "name": room.name, "is_dm": room.isDm,
                    "account": room.account < accounts.count ? accounts[room.account].label : "",
                ] as [String: Any]
            },
            "background": theme.background, "fg": theme.fg, "dim": theme.dim,
            "accent": theme.accent, "error": theme.error,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: list, options: [.sortedKeys]),
              data != shareList
        else { return }
        guard (try? data.write(to: OnThisPhone.file("share-rooms.json"), options: .atomic)) != nil
        else { return }
        shareList = data
        try? FileManager.default.removeItem(at: sharedFolder().appendingPathComponent("share-rooms.json"))
    }

    /// Take the notifications of these rooms off the lock screen and out of
    /// the notification centre (the extension puts the room's key in each
    /// as its thread).
    static func clearNotifications(of rooms: Set<String>) {
        guard !rooms.isEmpty else { return }
        let center = UNUserNotificationCenter.current()
        center.getDeliveredNotifications { delivered in
            let gone = delivered
                .filter { rooms.contains($0.request.content.threadIdentifier) }
                .map(\.request.identifier)
            if !gone.isEmpty { center.removeDeliveredNotifications(withIdentifiers: gone) }
        }
    }
}
