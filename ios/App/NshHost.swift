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
                store?.act(json: json)
            }
            reply.resolve()
        }
        // What the screens cannot do themselves: the system's pickers and
        // share sheet. What is picked goes to the conversation it was
        // asked for in (the store's, as when it was asked).
        view.handle("pickPhoto") { [weak self, weak store] _, reply in
            guard let store else { return reply.resolve() }
            self?.pickPhoto(for: store, in: store.conversation)
            reply.resolve()
        }
        view.handle("pickFile") { [weak self, weak store] _, reply in
            guard let store else { return reply.resolve() }
            self?.pickFile(for: store, in: store.conversation)
            reply.resolve()
        }
        view.handle("share") { [weak self] data, reply in
            if let path = data as? String {
                self?.present(UIActivityViewController(
                    activityItems: [URL(fileURLWithPath: path)], applicationActivities: nil))
            }
            reply.resolve()
        }
        view.handle("classic") { _, reply in
            UserDefaults.standard.set(true, forKey: "classicUI")
            reply.resolve()
        }
        view.handle("ready") { [weak self, weak store] _, reply in
            self?.ready = true
            // Everything there is to show, as one snapshot.
            store?.refresh()
            reply.resolve()
        }
    }

    private var pickerDelegate: PickerDelegate?

    private func present(_ controller: UIViewController) {
        var top = view?.window?.rootViewController
        while let presented = top?.presentedViewController { top = presented }
        top?.present(controller, animated: true)
    }

    private func pickPhoto(for store: Store, in place: Conversation) {
        var config = PHPickerConfiguration(photoLibrary: .shared())
        config.filter = .any(of: [.images, .videos])
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        let delegate = PickerDelegate { [weak store] data, name in
            store?.sendFile(data, name: name, in: place)
        }
        pickerDelegate = delegate
        picker.delegate = delegate
        present(picker)
    }

    private func pickFile(for store: Store, in place: Conversation) {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
        let delegate = PickerDelegate { [weak store] data, name in
            store?.sendFile(data, name: name, in: place)
        }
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
        DispatchQueue.main.async { store.nshShown = true }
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

    static func dismantleUIView(_ view: NshAppView, coordinator: ()) {
        NshBridge.shared.store?.nshShown = false
    }
}

/// Hands what a picker chose (its bytes and name) to `send`, on the main
/// thread.
final class PickerDelegate: NSObject, PHPickerViewControllerDelegate, UIDocumentPickerDelegate {
    private let send: @MainActor (Data, String) -> Void

    init(send: @escaping @MainActor (Data, String) -> Void) {
        self.send = send
    }

    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        picker.dismiss(animated: true)
        guard let provider = results.first?.itemProvider else { return }
        let type = provider.registeredContentTypes.first(where: { $0.conforms(to: .image) || $0.conforms(to: .movie) })
            ?? .image
        provider.loadFileRepresentation(for: type) { url, _, _ in
            guard let url, let data = try? Data(contentsOf: url) else { return }
            let name = url.lastPathComponent
            Task { @MainActor in self.send(data, name) }
        }
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first, let data = try? Data(contentsOf: url) else { return }
        let name = url.lastPathComponent
        Task { @MainActor in self.send(data, name) }
    }
}
