// SPDX-License-Identifier: MPL-2.0
//
// What of Rust's events the app itself reads, as Swift values: the
// accounts and rooms (push, the icon's number, the share extension's
// list), the conversation shown (where a picked file goes), the theme and
// the preferences. The nsh screens get every event as JSON and read it
// themselves (`ui/src/protocol.ts`). The JSON comes from mothrix-ffi's
// `view.rs`; keys are snake_case there and camelCase here
// (`JSONDecoder.mothrix`). Fields not used here are not declared:
// decoding skips them.

import Foundation

extension JSONDecoder {
    static var mothrix: JSONDecoder {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return decoder
    }
}

/// One event from Rust, by its `"type"`: those the app reads itself.
enum MothrixEvent: Decodable {
    case snapshot(Snapshot)
    case accounts([Account])
    case rooms([RoomEntry])
    case opened(room: String?, thread: String?)
    case settings(Settings)
    /// The reminders to come, for iOS to say at their times (`Alarms`).
    case reminderAlarms([Alarm])
    /// What only the screens read.
    case other(String)

    private enum Keys: String, CodingKey {
        case type, snapshot, accounts, rooms, room, thread, alarms
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Keys.self)
        let type = try c.decode(String.self, forKey: .type)
        switch type {
        case "snapshot": self = .snapshot(try c.decode(Snapshot.self, forKey: .snapshot))
        case "accounts": self = .accounts(try c.decode([Account].self, forKey: .accounts))
        case "rooms": self = .rooms(try c.decode([RoomEntry].self, forKey: .rooms))
        case "opened":
            self = .opened(
                room: try c.decodeIfPresent(String.self, forKey: .room),
                thread: try c.decodeIfPresent(String.self, forKey: .thread))
        case "settings": self = .settings(try Settings(from: decoder))
        case "reminder_alarms": self = .reminderAlarms(try c.decode([Alarm].self, forKey: .alarms))
        default: self = .other(type)
        }
    }
}

struct Snapshot: Decodable {
    var accounts: [Account]
    var rooms: [RoomEntry]
    var openRoom: String?
    var thread: String?
    var settings: Settings
}

struct Account: Decodable, Hashable {
    var profile: String
    var label: String
    /// What it counts for on the app's icon, as Rust decides it
    /// (`ClientState::badge`); the icon shows the sum.
    var badge: Int
}

struct RoomEntry: Decodable, Hashable, Identifiable {
    var id: String
    var account: Int
    var name: String
    var isDm: Bool
    var isInvite: Bool
    var isSpace: Bool
    var unread: Int
    var mentions: Int
}

struct Settings: Decodable {
    var prefs: Prefs
    var theme: Palette
}

/// The preferences the app goes by itself.
struct Prefs: Decodable, Equatable {
    var notifications: Bool
}

/// A theme's colours, `#rrggbb`.
struct Palette: Decodable, Hashable {
    var name: String
    var background: String
    var fg: String
    var dim: String
    var accent: String
    var border: String
    var selectionBg: String
    var selectionFg: String
    var unread: String
    var mention: String
    var error: String
    var success: String
    var senders: [String]

    /// The mothrix theme (the logo's colours), until Rust says otherwise.
    static let fallback = Palette(
        name: "mothrix", background: "#140a1e", fg: "#efdcb8", dim: "#7c6488",
        accent: "#f2c46d", border: "#3a2448", selectionBg: "#2e1a3d", selectionFg: "#f6e6c4",
        unread: "#ef8d27", mention: "#e8608f", error: "#e0565b", success: "#a9c98a",
        senders: ["#f2c46d"])
}
