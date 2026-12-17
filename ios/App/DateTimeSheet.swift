// SPDX-License-Identifier: MPL-2.0
//
// The system's picker of a date and time, as wheels, for a reminder at
// a time of one's own: the screens ask for it (`pickDateTime`) and get
// what was picked as they would get it from their own calendar
// ("2026-12-24T15:30", the phone's time), which Rust then reads. No time
// before now is offered.

import SwiftUI
import UIKit

final class DateTimeSheet: UIViewController {
    private let wheels = UIDatePicker()
    private let start: Date
    private let theme: Palette
    private var answer: ((Date?) -> Void)?

    /// `answer` is called once: with the time taken, or nil when the
    /// sheet went without one.
    init(start: Date, theme: Palette, answer: @escaping (Date?) -> Void) {
        self.start = start
        self.theme = theme
        self.answer = answer
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { fatalError("made in code") }

    /// The sheet with its bar ("Cancel", "Done"), half the screen high.
    static func presented(start: Date, theme: Palette, answer: @escaping (Date?) -> Void) -> UIViewController {
        let sheet = DateTimeSheet(start: start, theme: theme, answer: answer)
        let frame = UINavigationController(rootViewController: sheet)
        frame.overrideUserInterfaceStyle = sheet.overrideUserInterfaceStyle
        frame.view.tintColor = UIColor(theme.accentColor)
        if let page = frame.sheetPresentationController {
            page.detents = [.medium()]
            page.prefersGrabberVisible = true
        }
        return frame
    }

    /// The calendar the screens and Rust count in: the Gregorian one, in
    /// the phone's time zone. Not the user's own (`Calendar.current`),
    /// which may be the Buddhist (2569) or the Japanese one (an era's
    /// year), whose year Rust would read as a Gregorian one.
    static var phoneTime: Calendar {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        return calendar
    }

    /// What was picked as the screens' calendar says it, in the phone's
    /// own time: Rust reads it as typed text, in that zone.
    static func text(_ date: Date, calendar: Calendar = DateTimeSheet.phoneTime) -> String {
        let at = calendar.dateComponents([.year, .month, .day, .hour, .minute], from: date)
        return String(
            format: "%04d-%02d-%02dT%02d:%02d",
            at.year ?? 0, at.month ?? 0, at.day ?? 0, at.hour ?? 0, at.minute ?? 0)
    }

    /// The time `text` names (as `text(_:)` writes it), or nil.
    static func date(_ text: String, calendar: Calendar = DateTimeSheet.phoneTime) -> Date? {
        let parts = text.split(whereSeparator: { "-T:".contains($0) }).compactMap { Int($0) }
        guard parts.count == 5 else { return nil }
        return calendar.date(from: DateComponents(
            year: parts[0], month: parts[1], day: parts[2], hour: parts[3], minute: parts[4]))
    }

    /// Where the wheels start when nothing was picked yet: the next full
    /// hour.
    static func nextHour(after now: Date = Date(), calendar: Calendar = .current) -> Date {
        calendar.nextDate(
            after: now, matching: DateComponents(minute: 0, second: 0), matchingPolicy: .nextTime) ?? now
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        // The wheels' own colours follow light or dark: the theme's
        // background says which.
        let background = UIColor(theme.bg)
        var white: CGFloat = 0
        background.getWhite(&white, alpha: nil)
        overrideUserInterfaceStyle = white < 0.5 ? .dark : .light
        navigationController?.overrideUserInterfaceStyle = overrideUserInterfaceStyle
        view.backgroundColor = background
        title = "Date and time"
        navigationItem.leftBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .cancel, target: self, action: #selector(cancel))
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .done, target: self, action: #selector(take))

        wheels.datePickerMode = .dateAndTime
        wheels.preferredDatePickerStyle = .wheels
        wheels.minimumDate = Date()
        wheels.date = max(start, Date())
        wheels.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(wheels)
        NSLayoutConstraint.activate([
            wheels.centerXAnchor.constraint(equalTo: view.centerXAnchor),
            wheels.centerYAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerYAnchor),
            wheels.leadingAnchor.constraint(greaterThanOrEqualTo: view.leadingAnchor, constant: 8),
            wheels.trailingAnchor.constraint(lessThanOrEqualTo: view.trailingAnchor, constant: -8),
        ])
    }

    @objc private func cancel() {
        dismiss(animated: true)
    }

    @objc private func take() {
        let picked = wheels.date
        answer?(picked)
        answer = nil
        dismiss(animated: true)
    }

    /// Pulled down, or cancelled: no time.
    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        answer?(nil)
        answer = nil
    }
}
