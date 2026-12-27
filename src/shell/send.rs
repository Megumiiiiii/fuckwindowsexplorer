//! "Send to ..." entries: static verbs other programs registered, plus the
//! shortcuts in the user's SendTo folder.

use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendKind {
    /// A registry verb's command line, run once per item.
    Command(String),
    /// A SendTo shortcut, run once with every item.
    Shortcut(PathBuf),
}

#[derive(Debug, Clone)]
pub struct SendTarget {
    pub label: String,
    pub kind: SendKind,
    /// Shown directly in the menu instead of under "Send to".
    pub pinned: bool,
    pub files: bool,
    pub folders: bool,
}

/// Apps the user sends to all the time.
pub fn is_favourite(name: &str) -> bool {
    let name = name.to_lowercase();
    ["icyteru", "telegram"].iter().any(|k| name.contains(k))
}

/// Split a shell command line into program and arguments, with `%1` (or `%L`,
/// `%V`) replaced by `path`.
pub fn command_for(command: &str, path: &str) -> Option<(String, String)> {
    let command = command.trim();
    let (program, rest) = match command.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => match command.to_ascii_lowercase().find(".exe ") {
            Some(end) => command.split_at(end + 4),
            None => command.split_once(' ').unwrap_or((command, "")),
        },
    };
    let mut args = rest.trim().to_string();
    let mut placed = false;
    for mark in ["%1", "%L", "%l", "%V", "%v"] {
        if args.contains(mark) {
            // A quoted placeholder keeps its quotes; a bare one gets them.
            let quoted = format!("\"{mark}\"");
            args = args.replace(&quoted, &format!("\"{path}\""));
            args = args.replace(mark, &format!("\"{path}\""));
            placed = true;
        }
    }
    args = args.replace("%*", "").trim().to_string();
    if !placed {
        args = format!("{args} \"{path}\"").trim().to_string();
    }
    Some((program.to_string(), args))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icyteru_verbs_receive_the_file() {
        let (program, args) = command_for(
            r#""C:\Apps\Icyteru\icyteru.exe" --send-file "%1""#,
            r"D:\a b.txt",
        )
        .unwrap();
        assert_eq!(program, r"C:\Apps\Icyteru\icyteru.exe");
        assert_eq!(args, r#"--send-file "D:\a b.txt""#);
    }

    #[test]
    fn unquoted_programs_and_bare_placeholders_work() {
        let (program, args) = command_for(r"C:\Program Files\x\y.exe /open %1", "f g").unwrap();
        assert_eq!(program, r"C:\Program Files\x\y.exe");
        assert_eq!(args, r#"/open "f g""#);
        assert_eq!(command_for("tool.exe", "f").unwrap().1, r#""f""#);
    }
}
