// SPDX-License-Identifier: MPL-2.0

import Foundation

/// What the app keeps for itself and its extensions beside Rust's folders
/// and that is of this phone alone: the drafts, the rooms the share
/// extension lists. It is one folder of the shared one, `local`, left out
/// of device backups: a backup would carry what was written and never
/// sent, and the names of every chat, to wherever backups go.
enum OnThisPhone {
    private static let group = "group.de.tmrk.mothrix"

    /// The app group's folder (the app's own where there is none).
    static var shared: URL {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
            ?? FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
    }

    /// The folder, made if it is not there (once in a process). Its files
    /// can be read from the first unlock after the phone started, as the
    /// rest of the shared folder (new files take that from their folder).
    static func folder() -> URL { made }

    private static let made: URL = {
        let files = FileManager.default
        var folder = shared.appendingPathComponent("local", isDirectory: true)
        let afterFirstUnlock: [FileAttributeKey: Any] =
            [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        try? files.createDirectory(at: folder, withIntermediateDirectories: true, attributes: afterFirstUnlock)
        leaveOutOfBackups(&folder)
        return folder
    }()

    /// A file of that folder.
    static func file(_ name: String) -> URL {
        folder().appendingPathComponent(name)
    }

    /// Mark a file or folder (and with a folder all in it) as not to be
    /// backed up. The mark is the file's: one written anew in its place
    /// (an atomic write) has lost it, one appended to keeps it.
    static func leaveOutOfBackups(_ url: inout URL) {
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? url.setResourceValues(values)
    }
}
