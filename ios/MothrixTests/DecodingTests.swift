// SPDX-License-Identifier: MPL-2.0
//
// The JSON Rust sends, decoded as far as the app reads it itself (push,
// the icon's number, the share extension's rooms, the theme; the nsh
// screens read every event, `ui/protocol.test.tsx`). The fixtures are
// written by mothrix-ffi's test `what_the_swift_side_decodes`
// (MOTHRIX_WRITE_FIXTURES=1 cargo test -p mothrix-ffi): when a Rust type
// changes, write them again and see whether this still decodes.

import UserNotifications
import XCTest
@testable import Mothrix

final class DecodingTests: XCTestCase {
    private func fixture(_ name: String) throws -> Data {
        let here = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        return try Data(contentsOf: here.appendingPathComponent("Fixtures/\(name).json"))
    }

    func testTheSnapshotDecodes() throws {
        let event = try JSONDecoder.mothrix.decode(MothrixEvent.self, from: fixture("snapshot"))
        guard case .snapshot(let snapshot) = event else { return XCTFail("\(event)") }
        XCTAssertEqual(snapshot.accounts.count, 2)
        XCTAssertFalse(snapshot.rooms.isEmpty)
        XCTAssertEqual(snapshot.openRoom, "!a")
        XCTAssertEqual(snapshot.settings.theme.name, "mothrix")
        XCTAssertTrue(snapshot.settings.prefs.notifications)
    }

    /// The fixture holds one event of every kind Rust sends (its test does
    /// not compile when a kind is added without a sample): each decodes,
    /// those the app reads as what they are.
    func testEveryEventDecodes() throws {
        let events = try JSONDecoder.mothrix.decode([MothrixEvent].self, from: fixture("events"))
        XCTAssertGreaterThanOrEqual(events.count, 21)
        XCTAssertTrue(events.contains { if case .accounts(let list) = $0 { return !list.isEmpty }; return false })
        XCTAssertTrue(events.contains { if case .rooms(let list) = $0 { return !list.isEmpty }; return false })
        XCTAssertTrue(events.contains { if case .opened(let room, _) = $0 { return room != nil }; return false })
        XCTAssertTrue(events.contains { if case .settings(let settings) = $0 { return settings.theme.name == "mothrix" }; return false })
        XCTAssertTrue(events.contains { if case .other("timeline") = $0 { return true }; return false })
        let alarms = events.compactMap { if case .reminderAlarms(let list) = $0 { return list }; return nil }.first
        XCTAssertEqual(alarms?.first?.eventId, "$later")
        XCTAssertEqual(alarms?.first?.body, "Amy: bring the slides")
    }

    /// A reminder to come is a notification at its time that says where
    /// to go when it is tapped; one whose time has passed is none.
    func testAReminderToComeIsANotificationAtItsTime() throws {
        // A time far ahead: iOS says the next time of a trigger by the
        // clock as it is.
        let alarm = Alarm(room: "work/!b", thread: nil, eventId: "$later", at: 4_000_000_000,
                          title: "Reminder", body: "A message in Standup.")
        let before = Date(timeIntervalSince1970: 3_999_999_000)
        let request = try XCTUnwrap(Alarms.request(alarm, now: before))
        XCTAssertEqual(request.identifier, "reminder:work/!b|$later")
        XCTAssertEqual(request.content.body, "A message in Standup.")
        XCTAssertEqual(request.content.userInfo["mothrix_reminder_room"] as? String, "work/!b")
        XCTAssertEqual(request.content.userInfo["mothrix_reminder_event"] as? String, "$later")
        let trigger = try XCTUnwrap(request.trigger as? UNCalendarNotificationTrigger)
        XCTAssertEqual(trigger.nextTriggerDate(), Date(timeIntervalSince1970: 4_000_000_000))
        XCTAssertNil(Alarms.request(alarm, now: Date(timeIntervalSince1970: 4_000_000_000)))
    }

    /// What the wheels picked goes to the screens as their calendar
    /// would say it, in the phone's time, and is read back the same.
    func testAPickedTimeIsSaidAsTheCalendarSaysIt() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try XCTUnwrap(TimeZone(identifier: "Europe/Berlin"))
        let date = try XCTUnwrap(calendar.date(from: DateComponents(year: 2026, month: 12, day: 24, hour: 9, minute: 5)))
        XCTAssertEqual(DateTimeSheet.text(date, calendar: calendar), "2026-12-24T09:05")
        XCTAssertEqual(DateTimeSheet.date("2026-12-24T09:05", calendar: calendar), date)
        XCTAssertNil(DateTimeSheet.date("24.12.2026 9:05", calendar: calendar))
        // Nothing picked yet: the next full hour.
        let ten = try XCTUnwrap(calendar.date(from: DateComponents(year: 2026, month: 12, day: 24, hour: 10)))
        XCTAssertEqual(DateTimeSheet.nextHour(after: date, calendar: calendar), ten)
        // Whatever calendar the user chose: the year is the Gregorian one.
        XCTAssertEqual(DateTimeSheet.phoneTime.identifier, .gregorian)
        XCTAssertEqual(DateTimeSheet.phoneTime.timeZone, TimeZone.current)
        var buddhist = Calendar(identifier: .buddhist)
        buddhist.timeZone = calendar.timeZone
        let said = DateTimeSheet.text(date, calendar: DateTimeSheet.phoneTime)
        XCTAssertTrue(said.hasPrefix("2026-12-2"), said)
        XCTAssertTrue(DateTimeSheet.text(date, calendar: buddhist).hasPrefix("2569-"))
    }
}
