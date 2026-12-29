// SPDX-License-Identifier: MPL-2.0
//
// The screens made with nsh (ui/ in the repository): an NshAppView that
// gets every event of Rust as it comes (the JSON as Rust wrote it) and
// hands what the user does back as actions. The store stays: it keeps
// what the rest of the app needs (push, the icon's number, the share
// extension's rooms), and the app's lifecycle (pausing in the background)
// is unchanged.

import NativeShell
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// Where the nsh view stands, for Rust's events to reach it.
@MainActor
final class NshBridge {
    static let shared = NshBridge()
    private(set) weak var view: NshAppView?
    private(set) weak var store: Store?
    private var ready = false

    func attach(_ view: NshAppView, store: Store) {
        self.view = view
        self.store = store
        ready = false
        view.handle("act") { [weak store] data, reply in
            if let json = data as? String {
                // An action that names a file on this phone comes only
                // from the pickers and the recorder below (which go to
                // the store themselves), never from the screens: they
                // could send any file the app can read. (As the desktop
                // GUI's engine refuses them, `lines.rs`.)
                if let kind = Self.namesFile(json) {
                    store?.tell("Not done (\(kind)): a file is chosen in the app's pickers.")
                } else {
                    store?.act(json: json)
                }
            }
            reply.resolve()
        }
        // What the screens cannot do themselves: the system's pickers and
        // share sheet. What is picked goes to the conversation it was
        // asked for in, which the screens say (`room`, `thread`): the
        // store's may be another by the time their sheet was answered,
        // and Rust refuses what was begun in one that is shown no more.
        view.handle("pickPhoto") { [weak self, weak store] data, reply in
            guard let store else { return reply.resolve() }
            self?.pickPhoto(for: store, in: Self.askedIn(data) ?? store.conversation)
            reply.resolve()
        }
        view.handle("pickFile") { [weak self, weak store] data, reply in
            guard let store else { return reply.resolve() }
            self?.pickFile(for: store, in: Self.askedIn(data) ?? store.conversation)
            reply.resolve()
        }
        // A photo taken now, into the conversation it was asked in.
        view.handle("camera") { [weak self, weak store] data, reply in
            guard let store else { return reply.resolve() }
            self?.takePhoto(for: store, in: Self.askedIn(data) ?? store.conversation)
            reply.resolve()
        }
        // A voice message: started (answered with whether it records),
        // then sent or thrown away.
        view.handle("voiceStart") { [weak self, weak store] _, reply in
            guard let self, let store else { return reply.resolve(false) }
            self.voiceStartedIn = store.conversation
            // A call, say: the bar says so, and stops counting.
            self.recorder.whenStopped = { [weak self] seconds in
                self?.forward("{\"type\":\"voice_stopped\",\"seconds\":\(Int(seconds))}")
            }
            self.recorder.start()
            self.whenRecording(tries: 600) { started in
                if !started {
                    // The screens stop waiting now: a start still waiting
                    // for the permission must not record after it.
                    self.recorder.cancel()
                    if let problem = self.recorder.problem {
                        store.tell(problem)
                        self.recorder.problem = nil
                    }
                }
                reply.resolve(started)
            }
        }
        view.handle("voiceSend") { [weak self, weak store] _, reply in
            if let self, let store {
                if let voice = self.recorder.finish() {
                    store.sendVoice(voice.url, durationMs: voice.durationMs, waveform: voice.waveform, in: self.voiceStartedIn)
                } else {
                    store.tell("Not sent: the voice message is too short.")
                }
            }
            reply.resolve()
        }
        view.handle("voiceCancel") { [weak self] _, reply in
            self?.recorder.cancel()
            reply.resolve()
        }
        // A new picture for an account (`account`) or a room (`room`).
        view.handle("pickAvatar") { [weak self, weak store] data, reply in
            guard let store else { return reply.resolve() }
            let asked = data as? [String: Any] ?? [:]
            self?.pickAvatar(for: store, account: asked["account"] as? Int ?? 0, room: asked["room"] as? String)
            reply.resolve()
        }
        // A file Rust kept (an attachment, in the shared folder's cache),
        // through the share sheet: no other file of the app's.
        view.handle("share") { [weak self, weak store] data, reply in
            if let path = data as? String {
                if let file = Self.fetchedFile(path) {
                    self?.present(UIActivityViewController(activityItems: [file], applicationActivities: nil))
                } else {
                    store?.tell("Not shared: that is no file mothrix fetched.")
                }
            }
            reply.resolve()
        }
        // A file the screens asked for and Rust fetched: shown in Quick
        // Look (the app's root presents `store.mediaFile`).
        view.handle("openFile") { [weak store] data, reply in
            if let path = data as? String {
                if let file = Self.fetchedFile(path) {
                    store?.mediaFile = file
                } else {
                    store?.tell("Not opened: that is no file mothrix fetched.")
                }
            }
            reply.resolve()
        }
        // A date and time from the system's wheels (a reminder at a time
        // of one's own), starting at `at` where the screens name one:
        // answered with what was picked as their calendar says it, or
        // "" when the sheet went without.
        view.handle("pickDateTime") { [weak self, weak store] data, reply in
            guard let self, let store else { return reply.resolve("") }
            let at = ((data as? [String: Any])?["at"] as? String).flatMap { DateTimeSheet.date($0) }
            self.present(DateTimeSheet.presented(
                start: at ?? DateTimeSheet.nextHour(), theme: store.theme
            ) { picked in
                reply.resolve(picked.map { DateTimeSheet.text($0) } ?? "")
            })
        }
        // Which mothrix this is, for the settings' "About": Rust's version
        // (with the commit for a build that is not a release) and the
        // app's build number, and where the source is; as JSON.
        view.handle("about") { [weak store] _, reply in
            let about = ["version": store?.versionText ?? mothrixVersion(), "source": mothrixRepository()]
            let json = (try? JSONSerialization.data(withJSONObject: about))
                .flatMap { String(data: $0, encoding: .utf8) } ?? "{}"
            reply.resolve(json)
        }
        // The logs of the app and its extensions, through the share sheet.
        view.handle("sendLog") { [weak self, weak store] _, reply in
            reply.resolve()
            guard let store else { return }
            Task { @MainActor in
                if let file = await store.logFile() {
                    self?.present(UIActivityViewController(activityItems: [file], applicationActivities: nil))
                } else {
                    store.tell("The log could not be written.")
                }
            }
        }
        view.handle("ready") { [weak self, weak store] _, reply in
            self?.ready = true
            // Everything there is to show, as one snapshot.
            store?.refresh()
            reply.resolve()
        }
    }

    /// The conversation a host call was made in, as the screens say it
    /// with the call (`{"room": …, "thread": …}`, the thread null in the
    /// room itself); nil where they said none.
    nonisolated private static func askedIn(_ data: Any?) -> Conversation? {
        guard let asked = data as? [String: Any], let room = asked["room"] as? String else { return nil }
        return Conversation(room: room, thread: asked["thread"] as? String)
    }

    /// The kind of an action of the screens that names a file by its path
    /// (`upload_path`, `send_voice`, `set_avatar` with a `path`), which
    /// they may not; nil for every other, and for what is no JSON object
    /// (Rust says what is wrong with that).
    nonisolated private static func namesFile(_ json: String) -> String? {
        guard let action = (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? [String: Any],
              let kind = action["type"] as? String
        else { return nil }
        switch kind {
        case "upload_path", "send_voice":
            return kind
        case "set_avatar":
            guard let path = action["path"], !(path is NSNull) else { return nil }
            return kind
        default:
            return nil
        }
    }

    /// The file at `path`, if it lies where Rust puts what it fetched for
    /// the screens (the shared folder's `cache`) or in the temporary
    /// folder; nil for any other path. Links and `..` are followed first.
    nonisolated private static func fetchedFile(_ path: String) -> URL? {
        func parts(_ url: URL) -> [String] {
            url.standardizedFileURL.resolvingSymlinksInPath().pathComponents.filter { $0 != "/" }
        }
        let file = URL(fileURLWithPath: path).standardizedFileURL.resolvingSymlinksInPath()
        let named = parts(file)
        let folders = [
            sharedFolder().appendingPathComponent("cache", isDirectory: true),
            FileManager.default.temporaryDirectory,
        ]
        for folder in folders {
            let inside = parts(folder)
            if !inside.isEmpty, named.count > inside.count, Array(named.prefix(inside.count)) == inside {
                return file
            }
        }
        return nil
    }

    private var pickerDelegate: PickerDelegate?
    private var cameraDelegate: CameraDelegate?
    private let recorder = VoiceRecorder()
    private var voiceStartedIn: Conversation?

    /// Calls `done` once the recorder records (true) or gave up (false):
    /// it asks for the microphone first, which waits for the user.
    private func whenRecording(tries: Int, _ done: @escaping (Bool) -> Void) {
        if recorder.recording { return done(true) }
        if recorder.problem != nil || tries <= 0 { return done(false) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
            self?.whenRecording(tries: tries - 1, done) ?? done(false)
        }
    }

    private func takePhoto(for store: Store, in place: Conversation) {
        guard UIImagePickerController.isSourceTypeAvailable(.camera) else {
            store.tell("This device has no camera.")
            return
        }
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        let delegate = CameraDelegate { [weak store] image in
            // As JPEG, like a picked photo: no location goes out.
            if let jpeg = image?.jpegData(compressionQuality: 0.85) {
                store?.sendPicture(jpeg, name: "photo.jpg", in: place)
            }
        }
        cameraDelegate = delegate
        picker.delegate = delegate
        present(picker)
    }

    private func present(_ controller: UIViewController) {
        var top = view?.window?.rootViewController
        while let presented = top?.presentedViewController, !presented.isBeingDismissed { top = presented }
        // Something over it is on its way out (a message's menu whose
        // entry asked for this): UIKit presents nothing until it is
        // gone, so this comes after it.
        if let leaving = top?.presentedViewController {
            let after: () -> Void = { [weak self] in self?.present(controller) }
            if let transition = leaving.transitionCoordinator {
                transition.animate(alongsideTransition: nil) { _ in DispatchQueue.main.async(execute: after) }
            } else {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.35, execute: after)
            }
            return
        }
        top?.present(controller, animated: true)
    }

    private func pickPhoto(for store: Store, in place: Conversation) {
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.filter = .any(of: [.images, .videos])
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        let delegate = PickerDelegate(
            send: { [weak store] data, name in store?.sendFile(data, name: name, in: place) },
            file: { [weak store] file in store?.sendFile(at: file, in: place) })
        delegate.problem = { [weak store] text in store?.tell(text) }
        pickerDelegate = delegate
        picker.delegate = delegate
        present(picker)
    }

    /// A photo from the library, made at most 1024 points square-ish and
    /// a JPEG, as the account's or the room's picture.
    private func pickAvatar(for store: Store, account: Int, room: String?) {
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.filter = .images
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        let delegate = PickerDelegate(image: { [weak store] image in
            guard let data = Self.avatarJPEG(image) else { return }
            var fields: [String: Any] = ["data": data.base64EncodedString(), "account": account]
            if let room { fields["room"] = room }
            store?.act("set_avatar", fields)
        })
        pickerDelegate = delegate
        picker.delegate = delegate
        present(picker)
    }

    private static func avatarJPEG(_ image: UIImage) -> Data? {
        let side: CGFloat = 1024
        let scale = min(1, side / max(image.size.width, image.size.height))
        let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let small = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            image.draw(in: CGRect(origin: .zero, size: size))
        }
        return small.jpegData(compressionQuality: 0.85)
    }

    private func pickFile(for store: Store, in place: Conversation) {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
        let delegate = PickerDelegate(
            send: { [weak store] data, name in store?.sendFile(data, name: name, in: place) },
            file: { [weak store] file in store?.sendFile(at: file, in: place) })
        delegate.problem = { [weak store] text in store?.tell(text) }
        pickerDelegate = delegate
        picker.delegate = delegate
        present(picker)
    }

    /// One event of Rust, as JSON.
    func forward(_ json: String) {
        guard let view, ready else { return }
        view.send("event", json)
    }
}

/// The screens: the bundle in the app (`nsh/bundle.nshc`), or in a debug
/// build the one `nsh dev` serves when `MOTHRIX_NSH_DEV` names it
/// (`ws://<host>:8790/ws`), which reloads on every save.
struct NshScreen: UIViewRepresentable {
    @EnvironmentObject var store: Store

    func makeUIView(context: Context) -> NshAppView {
        let view = NshAppView()
        view.backgroundColor = UIColor(store.theme.bg)
        view.onError = { message in
            NSLog("nsh: %@", message)
        }
        NshBridge.shared.attach(view, store: store)
        #if DEBUG
        if let address = ProcessInfo.processInfo.environment["MOTHRIX_NSH_DEV"]
            ?? UserDefaults.standard.string(forKey: "nshDevServer"),
           let url = URL(string: address)
        {
            do {
                try view.connectDevServer(url)
                return view
            } catch {
                NSLog("nsh: no dev server at %@: %@", address, "\(error)")
            }
        }
        #endif
        if let bundle = Bundle.main.url(forResource: "bundle", withExtension: "nshc", subdirectory: "nsh") {
            do {
                try view.loadBundle(at: bundle)
            } catch {
                NSLog("nsh: the bundle does not load: %@", "\(error)")
            }
        }
        return view
    }

    func updateUIView(_ view: NshAppView, context: Context) {}
}

/// Hands what a picker chose on, on the main thread. A photo of the
/// library is drawn anew as JPEG first and goes to `send` (its bytes and
/// name); a film, and what the file picker chose, goes as the file it is
/// to `file`: put where Rust takes it from (`keptForUpload`), never read
/// into memory, which a long film would not fit into.
final class PickerDelegate: NSObject, PHPickerViewControllerDelegate, UIDocumentPickerDelegate {
    private let send: @MainActor (Data, String) -> Void
    private let file: @MainActor (URL) -> Void
    /// Told why nothing was sent, where there is something to say.
    var problem: (@MainActor (String) -> Void)?
    /// Set for a picture taken as an image (an avatar), not as a file.
    private var image: (@MainActor (UIImage) -> Void)?

    init(send: @escaping @MainActor (Data, String) -> Void, file: @escaping @MainActor (URL) -> Void) {
        self.send = send
        self.file = file
    }

    init(image: @escaping @MainActor (UIImage) -> Void) {
        self.send = { _, _ in }
        self.file = { _ in }
        self.image = image
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let provider = results.first?.itemProvider else { return }
        if let image {
            guard provider.canLoadObject(ofClass: UIImage.self) else { return }
            provider.loadObject(ofClass: UIImage.self) { object, _ in
                guard let picked = object as? UIImage else { return }
                Task { @MainActor in image(picked) }
            }
            return
        }
        let type = provider.registeredContentTypes.first(where: { $0.conforms(to: .image) || $0.conforms(to: .movie) })
            ?? .image
        provider.loadFileRepresentation(for: type) { url, _, error in
            // (The file is gone when this returns: copied or read here.)
            // None: it could not be fetched (from iCloud, for one).
            let what = type.conforms(to: .image) ? "picture" : "film"
            guard let url else {
                let why = error.map { " (\($0.localizedDescription))" } ?? ""
                Task { @MainActor in self.problem?("Not sent: the \(what) could not be loaded\(why).") }
                return
            }
            guard type.conforms(to: .image) else {
                guard let kept = keptForUpload(url, moving: false) else {
                    Task { @MainActor in self.problem?("Not sent: the film could not be kept.") }
                    return
                }
                Task { @MainActor in self.file(kept) }
                return
            }
            let data: Data
            do {
                data = try Data(contentsOf: url)
            } catch {
                let why = error.localizedDescription
                Task { @MainActor in self.problem?("Not sent: the picture could not be loaded (\(why)).") }
                return
            }
            // Drawn anew as JPEG, as the other ways a photo is sent: no
            // location or other metadata of it goes out, and every client
            // can show it (not HEIC). One that cannot be drawn is not
            // sent as it is: the file would carry all of that.
            guard let jpeg = UIImage(data: data)?.jpegData(compressionQuality: 0.85) else {
                Task { @MainActor in self.problem?("Not sent: the picture could not be read.") }
                return
            }
            Task { @MainActor in self.send(jpeg, "picture.jpg") }
        }
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first else { return }
        // Away from the main thread: where it cannot just be moved, a
        // large file would stop the screens until it is copied. (The
        // picker made a copy for the app: it stays after this returns,
        // and is moved.)
        Task.detached(priority: .userInitiated) {
            guard let kept = keptForUpload(url, moving: true) else {
                Task { @MainActor in self.problem?("Not sent: the file could not be kept.") }
                return
            }
            Task { @MainActor in self.file(kept) }
        }
    }
}

/// Hands the camera's photo (or nothing, when cancelled) to `taken`.
final class CameraDelegate: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
    private let taken: @MainActor (UIImage?) -> Void

    init(taken: @escaping @MainActor (UIImage?) -> Void) {
        self.taken = taken
    }

    func imagePickerController(
        _ picker: UIImagePickerController,
        didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]
    ) {
        picker.dismiss(animated: true)
        let image = info[.originalImage] as? UIImage
        Task { @MainActor in self.taken(image) }
    }

    func imagePickerControllerDidCancel(_ picker: UIImagePickerController) {
        picker.dismiss(animated: true)
    }
}
