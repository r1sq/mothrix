// SPDX-License-Identifier: MPL-2.0

import CryptoKit
import Foundation

/// The mark of a notification the extension made. What a notification
/// says about itself (`mothrix_room`, `mothrix_thread`) is otherwise
/// whatever its push said: a homeserver can send one the extension never
/// sees (without `mutable-content`), with a room of its choosing and the
/// category that offers Reply. So the extension signs the room, the
/// thread and the request's id of what it fetched itself, and the app
/// answers or reads only where that holds.
///
/// The key is made from the stores' passphrase (`StoreKey`), which only
/// the app and its extensions can read: nobody who sends pushes can make
/// a mark.
enum NotificationMark {
    /// Where it stands in a notification's `userInfo`.
    static let field = "mothrix_mark"

    private static func key() -> SymmetricKey? {
        guard let passphrase = StoreKey.passphrase() else { return nil }
        // A key of its own, for this alone: not the passphrase itself.
        return HKDF<SHA256>.deriveKey(
            inputKeyMaterial: SymmetricKey(data: Data(passphrase.utf8)),
            info: Data("mothrix notification mark".utf8),
            outputByteCount: 32)
    }

    /// The three as one text, each with its length before it, so that no
    /// two different rooms and threads make the same text.
    private static func signed(room: String, thread: String?, request: String) -> Data {
        var text = ""
        for part in [room, thread ?? "", request] {
            text += "\(part.utf8.count):\(part)"
        }
        return Data(text.utf8)
    }

    /// The mark for a notification about `room` (its key) and `thread`,
    /// shown for the request with this id. Nil where the Keychain gives
    /// no passphrase: such a notification offers no actions.
    static func make(room: String, thread: String?, request: String) -> String? {
        guard let key = key() else { return nil }
        let code = HMAC<SHA256>.authenticationCode(
            for: signed(room: room, thread: thread, request: request), using: key)
        return Data(code).base64EncodedString()
    }

    /// Whether a notification's `userInfo` carries the mark for the room
    /// and thread it names and the request it came in.
    static func holds(in info: [AnyHashable: Any], request: String) -> Bool {
        guard let room = info["mothrix_room"] as? String,
              let mark = info[field] as? String,
              let code = Data(base64Encoded: mark),
              let key = key()
        else { return false }
        return HMAC<SHA256>.isValidAuthenticationCode(
            code,
            authenticating: signed(room: room, thread: info["mothrix_thread"] as? String, request: request),
            using: key)
    }
}
