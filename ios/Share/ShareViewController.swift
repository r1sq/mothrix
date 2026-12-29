// SPDX-License-Identifier: MPL-2.0
//
// The share extension: "mothrix" in the share sheet of other apps. It shows
// the rooms the app last wrote for it (`share-rooms.json`, among what
// stays on this phone: `OnThisPhone`; the extension does not sync), and
// sends what was shared — pictures, files, links, text — through Rust's
// short-lived client on the shared store (`share`), once the tapped room
// is confirmed (a mistap sends nothing).

import ImageIO
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// What the app writes for the extension: rooms, most recent first, and
/// its colours.
struct ShareList: Decodable {
    struct Room: Decodable, Identifiable {
        var id: String
        var name: String
        var isDm: Bool
        var account: String
    }

    var rooms: [Room]
    var background: String
    var fg: String
    var dim: String
    var accent: String
    var error: String
}

final class ShareViewController: UIViewController {
    override func viewDidLoad() {
        super.viewDidLoad()
        let model = ShareModel(context: extensionContext)
        let host = UIHostingController(rootView: ShareView(model: model))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
        model.load()
    }
}

@MainActor
final class ShareModel: ObservableObject {
    @Published var list: ShareList?
    @Published var text = ""
    @Published var files: [URL] = []
    @Published var sending: String?
    @Published var problem: String?
    /// What was shared is still being read (a big file is being copied):
    /// nothing can be sent yet, it would go without it.
    @Published var loading = true
    /// The sheet was cancelled: what is read from now on is not kept.
    private var cancelled = false
    private let context: NSExtensionContext?

    init(context: NSExtensionContext?) { self.context = context }

    var folder: URL {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.de.tmrk.mothrix")
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    }

    func load() {
        // (In the shared folder itself: where the app wrote it before, and
        // still the newest until the app has run again.)
        if let data = (try? Data(contentsOf: OnThisPhone.file("share-rooms.json")))
            ?? (try? Data(contentsOf: folder.appendingPathComponent("share-rooms.json")))
        {
            let decoder = JSONDecoder()
            decoder.keyDecodingStrategy = .convertFromSnakeCase
            list = try? decoder.decode(ShareList.self, from: data)
        }
        let providers = (context?.inputItems as? [NSExtensionItem] ?? [])
            .flatMap { $0.attachments ?? [] }
        Task {
            var texts: [String] = []
            // What was a file and could not be read or copied, by name.
            var unread: [String] = []
            for provider in providers {
                var failed = false
                var copied: URL?
                do {
                    copied = try await Self.file(from: provider)
                } catch {
                    failed = true
                }
                if let file = copied {
                    if cancelled {
                        // Copied after the sheet was given up: `tidy` is past.
                        try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
                    } else {
                        files.append(file)
                    }
                } else if let line = await Self.text(from: provider) {
                    texts.append(line)
                } else if failed {
                    unread.append(Self.safeName(provider.suggestedName, or: "a file"))
                }
            }
            // Said, not dropped: what is sent now goes without them.
            if !unread.isEmpty, !cancelled {
                problem = "Could not be read, and is not sent: " + unread.joined(separator: ", ")
            }
            // Before what was shared, if something was typed meanwhile.
            let shared = texts.joined(separator: "\n")
            text = text.isEmpty ? shared : (shared.isEmpty ? text : text + "\n" + shared)
            loading = false
        }
    }

    func send(to room: ShareList.Room) {
        // Not a part of it, and not nothing as if it had been sent.
        guard !loading else { return }
        guard !files.isEmpty || !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            problem = "There is nothing to send."
            return
        }
        problem = nil
        sending = room.name
        let folder = folder.path
        let text = text
        let paths = files.map(\.path)
        Task.detached {
            StoreKey.handOver()
            let done = share(folder: folder, room: room.id, text: text, files: paths)
            await MainActor.run {
                guard let problem = done.problem else {
                    self.tidy()
                    self.context?.completeRequest(returningItems: nil)
                    return
                }
                self.sending = nil
                self.problem = self.notSent(problem, sent: Int(done.sent), of: paths.count, with: text)
            }
        }
    }

    /// Some of what was to go did not: the files that went, the first
    /// `sent`, and the message that went with them are taken off the
    /// sheet, so that the next try sends only the rest. Returns what to say.
    private func notSent(_ why: String, sent: Int, of count: Int, with message: String) -> String {
        guard sent > 0 else { return "Not sent: \(why)" }
        for file in files.prefix(sent) {
            try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        }
        files.removeFirst(min(sent, files.count))
        // (Not what was typed since.)
        if text == message { text = "" }
        return "\(sent) of \(count) files were sent, the ones above not: \(why)"
    }

    func cancel() {
        // Not while sending: Rust still reads the copies, and the sheet
        // closes once it is sent.
        guard sending == nil else { return }
        cancelled = true
        tidy()
        context?.cancelRequest(withError: NSError(domain: "mothrix", code: 0))
    }

    /// Delete the copies made of what was shared (each in a folder of its
    /// own, see `file(from:)`): sent or given up, they are not needed.
    private func tidy() {
        for file in files {
            try? FileManager.default.removeItem(at: file.deletingLastPathComponent())
        }
    }

    /// The name another app gave what it shares (or a file's own), as one
    /// part of a path: only what follows its last slash, without control
    /// characters and leading dots (so never ".." or a hidden file), and
    /// short enough for a file name; `fallback` when nothing is left.
    /// Each copy lies in a folder of its own, which `tidy` removes: a name
    /// that led out of it would have the wrong folder removed. (Not the
    /// main actor's, like `writeJPEG`: a provider's closure calls them.)
    nonisolated private static func safeName(_ suggested: String?, or fallback: String) -> String {
        let last = (suggested ?? "").split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? ""
        var name = String(last.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) })
        name = name.trimmingCharacters(in: .whitespaces)
        while name.hasPrefix(".") { name.removeFirst() }
        // A file name holds 255 bytes: the front goes short, what says
        // the kind of file stays.
        let kind = (name as NSString).pathExtension
        if name.utf8.count > 200, !kind.isEmpty, kind.utf8.count <= 20 {
            var front = (name as NSString).deletingPathExtension
            while front.utf8.count + kind.utf8.count + 1 > 200, !front.isEmpty { front.removeLast() }
            name = front + "." + kind
        }
        while name.utf8.count > 200 { name.removeLast() }
        return name.isEmpty ? fallback : name
    }

    /// The picture of `source` as a JPEG at `file`, its longer side at most
    /// 4096 pixels, turned upright. ImageIO makes the smaller picture
    /// while it reads: the whole one is never in memory (a 48 megapixel
    /// photo is some 190 MB decoded, more than a share extension may
    /// take). Nothing else of the picture goes into the file (no location).
    nonisolated private static func writeJPEG(from source: CGImageSource?, to file: URL) -> Bool {
        guard let source else { return false }
        // Never larger than the picture is: a small one stays its size.
        let said = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        let width = (said?[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue ?? 4096
        let height = (said?[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue ?? 4096
        let small: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: min(max(width, height, 1), 4096),
        ]
        guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, small as CFDictionary),
              let jpeg = CGImageDestinationCreateWithURL(file as CFURL, UTType.jpeg.identifier as CFString, 1, nil)
        else { return false }
        let quality: [CFString: Any] = [kCGImageDestinationLossyCompressionQuality: 0.85]
        CGImageDestinationAddImage(jpeg, image, quality as CFDictionary)
        return CGImageDestinationFinalize(jpeg)
    }

    /// A file that was shared could not be read or copied.
    private struct Unread: Error {}

    /// A picture (made JPEG: no location goes out, every client shows it),
    /// a film or any other file, copied where Rust can read it. Nothing
    /// for what is no file (a link, text); an error for a file that could
    /// not be read or written.
    private static func file(from provider: NSItemProvider) async throws -> URL? {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        if provider.hasItemConformingToTypeIdentifier(UTType.image.identifier) {
            let name = (safeName(provider.suggestedName, or: "picture") as NSString).deletingPathExtension
            let file = folder.appendingPathComponent((name.isEmpty ? "picture" : name) + ".jpg")
            // From its file where it has one (the file is gone when the
            // closure returns: made small in there), else from its bytes
            // as they are stored, which are far fewer than the picture's.
            var written: Bool = await withCheckedContinuation { done in
                _ = provider.loadFileRepresentation(for: .image) { url, _, _ in
                    let source = url.flatMap { CGImageSourceCreateWithURL($0 as CFURL, nil) }
                    done.resume(returning: writeJPEG(from: source, to: file))
                }
            }
            if !written, let data = try? await provider.loadData(for: .image) {
                written = writeJPEG(from: CGImageSourceCreateWithData(data as CFData, nil), to: file)
            }
            guard written else {
                try? FileManager.default.removeItem(at: folder)
                throw Unread()
            }
            return file
        }
        // A file is a file, also one of plain text (shared from Files): it
        // goes as it is, not as its path or as a message of its content.
        let isFile = provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier)
        let isLink = provider.hasItemConformingToTypeIdentifier(UTType.url.identifier) && !isFile
        let isText = provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) && !isFile
        guard !isLink, !isText,
              provider.hasItemConformingToTypeIdentifier(UTType.item.identifier)
        else {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
        let copied: URL? = await withCheckedContinuation { done in
            _ = provider.loadFileRepresentation(for: .item) { url, _, _ in
                guard let url else { return done.resume(returning: nil) }
                let copy = folder.appendingPathComponent(safeName(url.lastPathComponent, or: "file"))
                done.resume(returning: (try? FileManager.default.copyItem(at: url, to: copy)) != nil ? copy : nil)
            }
        }
        // Nothing came of it: its folder is not left behind, and it is
        // said (`load`) unless it turns out to be a link or text.
        guard let copied else {
            try? FileManager.default.removeItem(at: folder)
            throw Unread()
        }
        return copied
    }

    /// A link or plain text, for the message.
    private static func text(from provider: NSItemProvider) async -> String? {
        if provider.canLoadObject(ofClass: URL.self),
           let url = try? await provider.loadObject(ofClass: URL.self)
        {
            // A file that could not be copied is not sent as its path on
            // this phone.
            return url.isFileURL ? nil : url.absoluteString
        }
        if provider.canLoadObject(ofClass: String.self),
           let text = try? await provider.loadObject(ofClass: String.self)
        {
            return text
        }
        return nil
    }
}

extension NSItemProvider {
    func loadData(for type: UTType) async throws -> Data {
        try await withCheckedThrowingContinuation { done in
            _ = loadDataRepresentation(for: type) { data, error in
                if let data { done.resume(returning: data) } else {
                    done.resume(throwing: error ?? NSError(domain: "mothrix", code: 1))
                }
            }
        }
    }

    func loadObject<T: _ObjectiveCBridgeable>(ofClass: T.Type) async throws -> T
    where T._ObjectiveCType: NSItemProviderReading {
        try await withCheckedThrowingContinuation { done in
            _ = loadObject(ofClass: T.self) { value, error in
                if let value { done.resume(returning: value) } else {
                    done.resume(throwing: error ?? NSError(domain: "mothrix", code: 1))
                }
            }
        }
    }
}

struct ShareView: View {
    @ObservedObject var model: ShareModel
    @State private var filter = ""
    /// The room tapped: asked about before anything is sent.
    @State private var confirming: ShareList.Room?

    private func color(_ hex: String?, _ fallback: Color) -> Color {
        guard let hex, let value = UInt32(hex.dropFirst(), radix: 16) else { return fallback }
        return Color(red: Double((value >> 16) & 0xff) / 255,
                     green: Double((value >> 8) & 0xff) / 255,
                     blue: Double(value & 0xff) / 255)
    }

    var body: some View {
        let bg = color(model.list?.background, .black)
        let fg = color(model.list?.fg, .white)
        let dim = color(model.list?.dim, .gray)
        let accent = color(model.list?.accent, .orange)
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("send to …").bold().foregroundStyle(accent)
                Spacer()
                Button("[cancel]") { model.cancel() }
                    .foregroundStyle(accent)
                    .disabled(model.sending != nil)
            }
            if !model.files.isEmpty {
                Text(model.files.map(\.lastPathComponent).joined(separator: ", "))
                    .lineLimit(2).foregroundStyle(dim)
            }
            TextField("", text: $model.text, prompt: Text("message").foregroundColor(dim), axis: .vertical)
                .lineLimit(1...5)
            Rectangle().fill(dim.opacity(0.4)).frame(height: 1)
            TextField("", text: $filter, prompt: Text("find a room").foregroundColor(dim))
            if model.loading {
                HStack { ProgressView(); Text("reading what was shared …") }.foregroundStyle(dim)
            }
            if let sending = model.sending {
                HStack { ProgressView(); Text("sending to \(sending) …") }.foregroundStyle(dim)
            }
            if let problem = model.problem {
                Text(problem).foregroundStyle(color(model.list?.error, .red))
            }
            if let list = model.list {
                let several = Set(list.rooms.map(\.account)).count > 1
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 12) {
                        ForEach(rooms(list)) { room in
                            Button {
                                confirming = room
                            } label: {
                                HStack(spacing: 0) {
                                    Text(room.isDm ? "@ " : "# ").foregroundStyle(dim)
                                    Text(room.name).lineLimit(1).foregroundStyle(fg)
                                    Spacer()
                                    if several { Text(room.account).foregroundStyle(dim) }
                                }
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(model.sending != nil || model.loading)
                        }
                    }
                }
            } else {
                Text("Open mothrix once, then its rooms show here.").foregroundStyle(dim)
                Spacer()
            }
        }
        .confirmationDialog(
            confirmTitle,
            isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }),
            titleVisibility: .visible,
            presenting: confirming
        ) { room in
            Button("send") { model.send(to: room) }
            Button("cancel", role: .cancel) {}
        } message: { _ in
            Text(what)
        }
        .font(.system(.body, design: .monospaced))
        .padding(16)
        .background(bg)
        .foregroundStyle(fg)
        .preferredColorScheme(.dark)
    }

    /// "Send to # lunch?", with the account when there are several.
    private var confirmTitle: String {
        guard let room = confirming else { return "" }
        let mark = room.isDm ? "@" : "#"
        let several = Set(model.list?.rooms.map(\.account) ?? []).count > 1
        let account = several ? " (" + room.account + ")" : ""
        return "Send to " + mark + " " + room.name + account + "?"
    }

    /// What would go: the files by name, and the start of the message.
    private var what: String {
        var parts = model.files.map(\.lastPathComponent)
        let text = model.text.trimmingCharacters(in: .whitespacesAndNewlines)
        if !text.isEmpty { parts.append(text.count > 80 ? String(text.prefix(80)) + "…" : text) }
        return parts.joined(separator: "\n")
    }

    private func rooms(_ list: ShareList) -> [ShareList.Room] {
        let query = filter.lowercased()
        return query.isEmpty ? list.rooms : list.rooms.filter { $0.name.lowercased().contains(query) }
    }
}
