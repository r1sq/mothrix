// SPDX-License-Identifier: MPL-2.0
//
// Reminders while the app is closed: Rust says which are still to come
// (the event `reminder_alarms`, all of them each time), and each is
// handed to iOS as a notification of the app's own at its time. Rust
// decides which and with what words; here they are only scheduled, and
// those it no longer names are taken back. While the app is in front it
// says a reminder itself (Rust's notice), so iOS shows none then
// (`willPresent`).

import Foundation
import UserNotifications

/// One reminder to come, as Rust tells it.
struct Alarm: Decodable, Hashable {
    /// The room's key and the message: what a tap opens.
    var room: String
    var thread: String?
    var eventId: String
    /// When, in seconds since 1970.
    var at: Int
    var title: String
    var body: String
}

enum Alarms {
    /// What every reminder's notification is named with, in front of its
    /// room and message.
    static let prefix = "reminder:"

    static func identifier(_ alarm: Alarm) -> String {
        "\(prefix)\(alarm.room)|\(alarm.eventId)"
    }

    /// The notification of `alarm`, or none where its time has passed
    /// (the app says that one itself).
    static func request(_ alarm: Alarm, now: Date = Date()) -> UNNotificationRequest? {
        let date = Date(timeIntervalSince1970: TimeInterval(alarm.at))
        guard date > now else { return nil }
        let note = UNMutableNotificationContent()
        note.title = alarm.title
        note.body = alarm.body
        note.sound = .default
        // Not the room's: opening the room, or reading it elsewhere,
        // takes the room's notifications away, and a reminder stays.
        note.threadIdentifier = "reminder"
        note.userInfo["mothrix_reminder_room"] = alarm.room
        note.userInfo["mothrix_reminder_event"] = alarm.eventId
        // A point in time, whatever zone the phone is in by then.
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(identifier: "UTC")!
        var at = calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        at.calendar = calendar
        at.timeZone = calendar.timeZone
        return UNNotificationRequest(
            identifier: identifier(alarm), content: note,
            trigger: UNCalendarNotificationTrigger(dateMatching: at, repeats: false))
    }

    /// iOS is to show these, and no other reminder: one named again
    /// replaces what was scheduled for it (another time).
    static func follow(_ alarms: [Alarm]) {
        let center = UNUserNotificationCenter.current()
        let requests = alarms.compactMap { request($0) }
        let wanted = Set(requests.map(\.identifier))
        center.getPendingNotificationRequests { pending in
            let gone = pending.map(\.identifier).filter { $0.hasPrefix(prefix) && !wanted.contains($0) }
            if !gone.isEmpty { center.removePendingNotificationRequests(withIdentifiers: gone) }
            for request in requests {
                center.add(request) { error in
                    if let error { print("mothrix: reminder not scheduled: \(error)") }
                }
            }
        }
    }

    /// The app is in front: it says itself what is due, so the
    /// notifications iOS showed meanwhile go.
    static func clearShown() {
        let center = UNUserNotificationCenter.current()
        center.getDeliveredNotifications { delivered in
            let shown = delivered.map(\.request.identifier).filter { $0.hasPrefix(prefix) }
            if !shown.isEmpty { center.removeDeliveredNotifications(withIdentifiers: shown) }
        }
    }
}
