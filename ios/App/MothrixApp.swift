// SPDX-License-Identifier: MPL-2.0
//
// The app: starts mothrix, asks for push notifications, and shows the sign-in
// or the room list.

import QuickLook
import SwiftUI
import UniformTypeIdentifiers
import UserNotifications

@main
struct MothrixApp: App {
    @UIApplicationDelegateAdaptor(AppDelegate.self) var delegate
    @StateObject private var store = Store()
    @Environment(\.scenePhase) private var phase

    var body: some Scene {
        WindowGroup {
            Root()
                .environmentObject(store)
                .onAppear {
                    delegate.store = store
                    store.start()
                    // A notification tapped before there was a store (the
                    // app was not running): its room opens now.
                    if let room = delegate.takeWaiting() {
                        store.openFromNotification(room)
                    }
                    if let reminder = delegate.takeWaitingReminder() {
                        store.openReminder(room: reminder.room, event: reminder.event)
                    }
                    // Started by iOS in the background (for a notification's
                    // Reply, say): the phase never changes to it, so it is
                    // paused here, as an app that went there is.
                    if UIApplication.shared.applicationState == .background {
                        store.pause()
                    }
                }
                .onChange(of: phase) { _, phase in
                    store.focus(phase == .active)
                    // While the app was away, pushes set the icon's number
                    // to their server's count. The rooms may then be what
                    // the app knew already (read on another device, or in
                    // the room left open), and the list never changes: the
                    // app says its own number again here, and follows the
                    // rooms as they sync.
                    if phase == .active {
                        store.showBadge(again: true)
                        // What came due meanwhile the app says itself now.
                        Alarms.clearShown()
                    }
                    if phase == .background {
                        store.pause()
                    }
                }
        }
    }
}

struct Root: View {
    @EnvironmentObject var store: Store

    var body: some View {
        Group {
            if !store.started {
                // While Rust starts: the logo, as the terminal's start screen.
                VStack(spacing: 12) {
                    Moth(size: 280)
                    Text("mothrix").font(.mono(.title)).foregroundStyle(store.theme.accentColor)
                    if let problem = store.startProblem {
                        Text(problem)
                            .font(.mono(.footnote))
                            .foregroundStyle(store.theme.errorColor)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal)
                    } else {
                        ProgressView().tint(store.theme.accentColor)
                    }
                }
            } else {
                // The screens made with nsh (ui/), signing in included;
                // attachments open over them.
                NshScreen().ignoresSafeArea()
                    .quickLookPreview(Binding(
                        get: { ShownPicture(store.mediaFile) == nil ? store.mediaFile : nil },
                        set: { store.mediaFile = $0 }
                    ))
                    .fullScreenCover(item: Binding(
                        get: { ShownPicture(store.mediaFile) },
                        set: { if $0 == nil { store.mediaFile = nil } }
                    )) { picture in
                        PictureViewer(file: picture.file) { store.mediaFile = nil }
                    }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(store.theme.bg)
        .foregroundStyle(store.theme.text)
        .preferredColorScheme(.dark)
    }
}

/// Push: permission, the token, and taps on notifications.
/// A picture the screens asked for, over them: pulled down (or with ✕)
/// it closes, pinched or tapped twice it is larger, and it can be
/// shared. Quick Look, which showed pictures before, moves a picture
/// that is pulled down and stays (seen in the simulator, iOS 27.2);
/// every other kind of file is still its.
struct PictureViewer: View {
    let file: URL
    let close: () -> Void
    @State private var image: UIImage?
    /// While it is pulled down, at its usual size.
    @State private var pulled: CGFloat = 0
    @State private var scale: CGFloat = 1
    @State private var pinching: CGFloat = 1
    /// Where a larger picture was moved to, and is being moved.
    @State private var moved: CGSize = .zero
    @State private var moving: CGSize = .zero

    /// Pulled down this far (points), or let go on its way there, it closes.
    private static let closes: CGFloat = 110

    var body: some View {
        ZStack {
            Color.black.opacity(1 - min(pulled / 500, 0.6)).ignoresSafeArea()
            if let image {
                Image(uiImage: image)
                    .resizable()
                    .scaledToFit()
                    .scaleEffect(scale * pinching)
                    .offset(x: moved.width + moving.width, y: moved.height + moving.height + pulled)
                    .accessibilityIdentifier("picture")
            }
        }
        .contentShape(Rectangle())
        .gesture(drag)
        .simultaneousGesture(pinch)
        .onTapGesture(count: 2) {
            withAnimation(.spring(duration: 0.25)) {
                scale = scale > 1 ? 1 : 2.5
                moved = .zero
            }
        }
        .overlay(alignment: .top) {
            HStack {
                Button(action: close) {
                    Image(systemName: "xmark").font(.body.weight(.semibold)).padding(12)
                }
                .accessibilityLabel("Close")
                Spacer()
                ShareLink(item: file) {
                    Image(systemName: "square.and.arrow.up").font(.body.weight(.semibold)).padding(12)
                }
            }
            .foregroundStyle(.white)
            .padding(.horizontal, 8)
            .opacity(pulled > 0 ? 0 : 1)
        }
        .presentationBackground(.clear)
        .task { image = UIImage(contentsOfFile: file.path) }
    }

    private var drag: some Gesture {
        DragGesture(minimumDistance: 8)
            .onChanged { value in
                if scale > 1 {
                    moving = value.translation
                } else {
                    pulled = max(0, value.translation.height)
                }
            }
            .onEnded { value in
                if scale > 1 {
                    moved.width += value.translation.width
                    moved.height += value.translation.height
                    moving = .zero
                } else if value.translation.height > Self.closes
                    || value.predictedEndTranslation.height > Self.closes * 3 {
                    close()
                } else {
                    withAnimation(.spring(duration: 0.25)) { pulled = 0 }
                }
            }
    }

    private var pinch: some Gesture {
        MagnifyGesture()
            .onChanged { pinching = $0.magnification }
            .onEnded { value in
                scale = min(max(scale * value.magnification, 1), 6)
                pinching = 1
                if scale == 1 { withAnimation(.spring(duration: 0.25)) { moved = .zero } }
            }
    }
}

/// A picture to show in `PictureViewer`: a still image this device can
/// draw. An animated one (a GIF) and every other file are Quick Look's.
struct ShownPicture: Identifiable {
    let file: URL
    var id: URL { file }

    init?(_ file: URL?) {
        guard let file, let kind = UTType(filenameExtension: file.pathExtension),
              kind.conforms(to: .image), !kind.conforms(to: .gif) else { return nil }
        self.file = file
    }
}

final class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    weak var store: Store?
    /// The room of a notification tapped before `store` was set.
    private var waiting: String?

    /// The reminder of a notification tapped before `store` was set.
    private var waitingReminder: (room: String, event: String)?

    /// That reminder, once.
    func takeWaitingReminder() -> (room: String, event: String)? {
        let reminder = waitingReminder
        waitingReminder = nil
        return reminder
    }

    /// That room, once.
    func takeWaiting() -> String? {
        let room = waiting
        waiting = nil
        return room
    }

    func application(
        _ application: UIApplication,
        didFinishLaunchingWithOptions options: [UIApplication.LaunchOptionsKey: Any]? = nil
    ) -> Bool {
        let center = UNUserNotificationCenter.current()
        center.delegate = self
        // What can be done right on a message's notification.
        let reply = UNTextInputNotificationAction(
            identifier: "reply", title: "Reply", options: [],
            textInputButtonTitle: "Send", textInputPlaceholder: "message")
        let read = UNNotificationAction(identifier: "read", title: "Mark as read", options: [])
        center.setNotificationCategories([
            UNNotificationCategory(identifier: "message", actions: [reply, read],
                                   intentIdentifiers: [], options: []),
        ])
        center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
            guard granted else { return }
            DispatchQueue.main.async {
                // Not when the "notifications" switch is known to be off
                // (the store follows the switch from then on).
                if self.store?.prefs?.notifications != false {
                    application.registerForRemoteNotifications()
                }
            }
        }
        return true
    }

    func application(
        _ application: UIApplication,
        didRegisterForRemoteNotificationsWithDeviceToken token: Data
    ) {
        Task { @MainActor in self.store?.setPushToken(token) }
    }

    func application(
        _ application: UIApplication,
        didFailToRegisterForRemoteNotificationsWithError error: Error
    ) {
        print("mothrix: no push token: \(error)")
    }

    /// In the front, the room list shows what is new: no banner, and the
    /// icon's number stays the app's own (the push brings its server's
    /// count, also for a message the open room has read already; the
    /// notification extension has kept that count, so the app says its
    /// own again). Only our own word that an answer did not go out is
    /// shown here too; a reminder of the app's own (`Alarms`) is not,
    /// since the app says it itself then.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        if notification.request.content.userInfo["mothrix_problem"] != nil {
            return [.banner, .list]
        }
        await MainActor.run {
            if let store = self.store { store.showBadge(again: true) }
        }
        return []
    }

    /// A tap opens the room the extension wrote into the notification;
    /// "Reply" and "Mark as read" do their work without opening the app.
    /// Those two only for a notification that carries the extension's
    /// mark: a push the extension never saw can name any room, and what
    /// is typed into its Reply would go there.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        let request = response.notification.request
        let info = request.content.userInfo
        // A reminder of the app's own (`Alarms`): its message opens.
        if let room = info["mothrix_reminder_room"] as? String,
           let event = info["mothrix_reminder_event"] as? String {
            guard response.actionIdentifier == UNNotificationDefaultActionIdentifier else { return }
            await MainActor.run {
                if let store = self.store {
                    store.openReminder(room: room, event: event)
                } else {
                    self.waitingReminder = (room, event)
                }
            }
            return
        }
        guard let room = info["mothrix_room"] as? String else { return }
        // The thread the message is in: an answer goes there too.
        let thread = info["mothrix_thread"] as? String
        switch response.actionIdentifier {
        case "reply", "read":
            guard NotificationMark.holds(in: info, request: request.identifier) else {
                if response.actionIdentifier == "reply" {
                    await Self.say("Not sent", "This notification was not made by mothrix: your answer was not sent.")
                }
                return
            }
            if response.actionIdentifier == "reply" {
                let text = (response as? UNTextInputNotificationResponse)?.userText ?? ""
                await Self.answer(room: room, text: text, thread: thread)
            } else {
                await Self.answer(room: room, text: nil, thread: nil)
            }
            // Nothing may hold the store when iOS suspends the app again.
            await MainActor.run {
                if UIApplication.shared.applicationState == .background {
                    self.store?.pause()
                }
            }
        case UNNotificationDefaultActionIdentifier:
            await MainActor.run {
                if let store = self.store {
                    store.openFromNotification(room)
                } else {
                    self.waiting = room
                }
            }
        default:
            break
        }
    }

    /// Send (if there is text) and read the room up to its newest message.
    /// Rust's `respond` has the running app's accounts do it; when iOS
    /// just woke the app for this and none run yet, it uses a short-lived
    /// client of its own on the shared store. iOS is asked for the time
    /// it takes.
    private static func answer(room: String, text: String?, thread: String?) async {
        let folder = sharedFolder().path
        let time = await MainActor.run { BackgroundTime("answer") }
        let failed: String? = await withCheckedContinuation { done in
            DispatchQueue.global(qos: .userInitiated).async {
                // (iOS may have started the app just for this.)
                StoreKey.handOver()
                do {
                    try respond(folder: folder, room: room, text: text, thread: thread)
                    done.resume(returning: nil)
                } catch {
                    done.resume(returning: "\(error)")
                }
            }
        }
        Store.clearNotifications(of: [room])
        if let failed, text != nil {
            // Say so: the answer did not go out.
            await say("Not sent", "Your answer could not be sent: \(failed)", room: room)
        }
        await MainActor.run { time.end() }
    }

    /// A notification of the app's own: that an answer did not go out. A
    /// tap opens `room`, if one is named.
    private static func say(_ title: String, _ body: String, room: String? = nil) async {
        let note = UNMutableNotificationContent()
        note.title = title
        note.body = body
        if let room {
            note.threadIdentifier = room
            note.userInfo["mothrix_room"] = room
        }
        // Shown also while the app is in front (`willPresent`).
        note.userInfo["mothrix_problem"] = true
        try? await UNUserNotificationCenter.current().add(
            UNNotificationRequest(identifier: UUID().uuidString, content: note, trigger: nil))
    }
}

/// Time asked of iOS for what a notification's action begins in the
/// background, given back once: when it is done, or when iOS says the time
/// is over (an app that does not give it back then is ended). Rust goes
/// on until its own limit; the app is suspended meanwhile, as it is when
/// no time was given. Nothing is paused from there: a pause still on its
/// way when the app comes back would stop the sync of an app in front.
@MainActor
private final class BackgroundTime {
    private var task = UIBackgroundTaskIdentifier.invalid

    init(_ name: String) {
        task = UIApplication.shared.beginBackgroundTask(withName: name) { [weak self] in
            self?.end()
        }
    }

    func end() {
        guard task != .invalid else { return }
        UIApplication.shared.endBackgroundTask(task)
        task = .invalid
    }
}
