// SPDX-License-Identifier: MPL-2.0

//! The menu entry, icon and man page of a program downloaded from a
//! release (Linux). A package installs these itself; the bare program
//! puts them into the user's data folder (`~/.local/share`) at each
//! start, so that it shows up among the desktop's applications, its
//! notifications find the moth by name and `man mothrix` works. A file is
//! written only where it differs, and the entry follows the program where
//! it was moved to. A menu entry by that name that mothrix did not write
//! (one of the user's own) is left alone.

use std::path::{Path, PathBuf};

/// The package's menu entry, which this one is made from.
const ENTRY: &str = include_str!("../../../packaging/mothrix.desktop");

/// The man page.
const MAN: &str = include_str!("../../../docs/mothrix.1");

/// The line that says mothrix wrote the entry, so it may write it again.
const MARK: &str = "X-Mothrix-Written=true";

/// Put the menu entry (starting `program`), the icon and the man page in
/// place under the data folder. Best effort: a file that cannot be
/// written is left out, and nothing is said.
/// Not for a program in a folder others may write to (a try from
/// `/tmp`): once it is gone, someone else's program of that name would be
/// what the menu starts.
pub fn install(program: &Path) {
    let Some(share) = dirs::data_dir() else {
        return;
    };
    if others_may_write(program) {
        return;
    }
    install_into(&share, program);
}

/// Whether a folder `program` lies in may be written to by others.
fn others_may_write(program: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    program.ancestors().skip(1).any(|folder| {
        std::fs::metadata(folder).is_ok_and(|meta| meta.permissions().mode() & 0o002 != 0)
    })
}

fn install_into(share: &Path, program: &Path) {
    for file in files(share, program) {
        let present = std::fs::read(&file.path).ok();
        let ours = match &present {
            None => true,
            Some(_) if !file.only_ours => true,
            Some(bytes) => String::from_utf8_lossy(bytes).lines().any(|l| l == MARK),
        };
        if ours && present.as_deref() != Some(file.bytes.as_slice()) {
            if let Some(dir) = file.path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&file.path, &file.bytes);
        }
    }
}

struct File {
    path: PathBuf,
    bytes: Vec<u8>,
    /// Written over only where mothrix wrote it before (the menu entry).
    only_ours: bool,
}

fn files(share: &Path, program: &Path) -> Vec<File> {
    let mut files = vec![
        File {
            path: share.join("icons/hicolor/128x128/apps/mothrix.png"),
            bytes: crate::notify::ICON.to_vec(),
            only_ours: false,
        },
        File {
            path: share.join("man/man1/mothrix.1"),
            bytes: MAN.as_bytes().to_vec(),
            only_ours: false,
        },
    ];
    if let Some(entry) = entry(program) {
        files.push(File {
            path: share.join("applications/mothrix.desktop"),
            bytes: entry.into_bytes(),
            only_ours: true,
        });
    }
    files
}

/// The menu entry, starting the program at `program`; none for a path
/// that is not text or holds control characters.
fn entry(program: &Path) -> Option<String> {
    let path = program.to_str()?;
    if path.chars().any(char::is_control) {
        return None;
    }
    let mut lines = Vec::new();
    for line in ENTRY.lines() {
        if line.starts_with("Exec=") {
            lines.push(format!("Exec={}", exec_value(path)));
            lines.push(format!("TryExec={}", path.replace('\\', "\\\\")));
        } else {
            lines.push(line.to_owned());
        }
    }
    lines.push(MARK.to_owned());
    Some(lines.join("\n") + "\n")
}

/// A program's path as the `Exec` key of a desktop entry wants it: in
/// double quotes when it holds a character the specification reserves,
/// with `"`, `` ` ``, `$` and `\` escaped inside them, `%` doubled, and
/// then every backslash doubled, as in any value of the file.
fn exec_value(path: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(', ')', '`',
    ];
    let quoted = if path.contains(RESERVED) {
        let mut inner = String::new();
        for c in path.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                inner.push('\\');
            }
            inner.push(c);
        }
        format!("\"{inner}\"")
    } else {
        path.to_owned()
    };
    quoted.replace('%', "%%").replace('\\', "\\\\")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mothrix-menu-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_program_in_a_folder_others_may_write_to_gets_no_entry() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mothrix-menu-{}", std::process::id()));
        let open = dir.join("open");
        std::fs::create_dir_all(&open).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(others_may_write(&open.join("mothrix")));
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).unwrap();
        // The temp folder itself is one others write to.
        assert_eq!(
            others_may_write(&open.join("mothrix")),
            std::env::temp_dir()
                .ancestors()
                .any(|f| std::fs::metadata(f).is_ok_and(|m| m.permissions().mode() & 0o002 != 0))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_entry_starts_the_program_where_it_is() {
        let entry = entry(Path::new("/home/a/.local/bin/mothrix")).unwrap();
        assert!(entry.contains("\nExec=/home/a/.local/bin/mothrix\n"));
        assert!(entry.contains("\nTryExec=/home/a/.local/bin/mothrix\n"));
        assert!(entry.contains("\nIcon=mothrix\n"));
        assert!(entry.contains("\nTerminal=true\n"));
        assert!(entry.ends_with(&format!("{MARK}\n")));
        assert_eq!(entry.matches("Exec=").count(), 2, "{entry}");
    }

    #[test]
    fn a_path_with_spaces_and_marks_is_quoted_as_the_specification_says() {
        assert_eq!(
            exec_value("/home/a b/50% $x/mothrix"),
            r#""/home/a b/50%% \\$x/mothrix""#
        );
        assert_eq!(
            exec_value("/opt/mothrix-0.5/mothrix"),
            "/opt/mothrix-0.5/mothrix"
        );
        assert_eq!(entry(Path::new("/tmp/a\nb")), None);
    }

    #[test]
    fn files_are_written_once_and_follow_the_program() {
        let share = scratch("follow");
        install_into(&share, Path::new("/one/mothrix"));
        let desktop = share.join("applications/mothrix.desktop");
        let icon = share.join("icons/hicolor/128x128/apps/mothrix.png");
        assert!(
            std::fs::read_to_string(&desktop)
                .unwrap()
                .contains("Exec=/one/mothrix\n")
        );
        assert_eq!(std::fs::read(&icon).unwrap(), crate::notify::ICON);
        assert!(share.join("man/man1/mothrix.1").exists());

        let before = std::fs::metadata(&icon).unwrap().modified().unwrap();
        install_into(&share, Path::new("/two/mothrix"));
        assert!(
            std::fs::read_to_string(&desktop)
                .unwrap()
                .contains("Exec=/two/mothrix\n")
        );
        assert_eq!(
            std::fs::metadata(&icon).unwrap().modified().unwrap(),
            before
        );
        let _ = std::fs::remove_dir_all(&share);
    }

    #[test]
    fn an_entry_of_the_user_s_own_is_left_alone() {
        let share = scratch("own");
        let desktop = share.join("applications/mothrix.desktop");
        std::fs::create_dir_all(desktop.parent().unwrap()).unwrap();
        std::fs::write(&desktop, "[Desktop Entry]\nExec=my-wrapper\n").unwrap();
        install_into(&share, Path::new("/one/mothrix"));
        assert_eq!(
            std::fs::read_to_string(&desktop).unwrap(),
            "[Desktop Entry]\nExec=my-wrapper\n"
        );
        assert!(
            share
                .join("icons/hicolor/128x128/apps/mothrix.png")
                .exists()
        );
        let _ = std::fs::remove_dir_all(&share);
    }
}
