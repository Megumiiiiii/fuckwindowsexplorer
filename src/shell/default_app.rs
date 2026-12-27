//! "Replace File Explorer": Win+E, folders, drives and "Show in folder" open
//! in this program.
//! Per-user registry only (no admin), and every value we overwrite is saved so
//! turning it off puts things back. "Show in folder" goes through the `Folder`
//! class, which Control Panel and the Recycle Bin use too: the program hands
//! those back to Explorer.

/// The registry operations needed, relative to `HKCU\Software`.
pub trait Registry {
    /// `name` "" is the key's default value.
    fn get(&self, key: &str, name: &str) -> Option<String>;
    fn set(&mut self, key: &str, name: &str, data: &str) -> Result<(), String>;
    fn delete_value(&mut self, key: &str, name: &str);
    /// Remove the key if it has neither values nor subkeys.
    fn delete_if_empty(&mut self, key: &str);
}

const BACKUP: &str = r"fuckwindowsexplorer\DefaultBackup";
/// The class Windows launches for Win+E.
const WIN_E: &str = r"Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

/// The same small set rustyfiles (and Files) use: `Folder` covers folders,
/// drives and "Show in folder"; the class Windows launches for Win+E.
fn values(exe: &str) -> Vec<(String, &'static str, String)> {
    let open = format!("\"{exe}\" \"%1\"");
    let mut out = Vec::new();
    let mut command = |key: String, data: String| {
        out.push((key.clone(), "", data));
        // An empty DelegateExecute stops the machine-wide COM handler winning.
        out.push((key, "DelegateExecute", String::new()));
    };
    for verb in ["open", "explore"] {
        command(
            format!(r"Classes\Folder\shell\{verb}\command"),
            open.clone(),
        );
    }
    command(
        format!(r"{WIN_E}\shell\opennewwindow\command"),
        format!("\"{exe}\""),
    );
    out
}

/// `Directory` helps a few programs that look there, but is only filled in when
/// nothing else (an editor, another file manager) has claimed it.
fn directory_values(reg: &impl Registry, exe: &str) -> Vec<(String, &'static str, String)> {
    let shell = r"Classes\Directory\shell".to_string();
    let command = r"Classes\Directory\shell\open\command".to_string();
    let default = reg.get(&shell, "").unwrap_or_default();
    let taken = !(default.is_empty() || default.eq_ignore_ascii_case("open"))
        || reg
            .get(&command, "")
            .is_some_and(|c| !c.to_lowercase().contains("fuckwindowsexplorer"));
    if taken {
        return Vec::new();
    }
    vec![
        (command.clone(), "", format!("\"{exe}\" \"%1\"")),
        (command, "DelegateExecute", String::new()),
        (shell, "", "open".into()),
    ]
}

/// Everything any version has written, for undoing.
fn touched() -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> =
        values("").into_iter().map(|(k, n, _)| (k, n)).collect();
    // `Drive` was taken up to 0.6.0.
    for class in [r"Classes\Directory", r"Classes\Drive"] {
        let command = format!(r"{class}\shell\open\command");
        out.push((command.clone(), ""));
        out.push((command, "DelegateExecute"));
        out.push((format!(r"{class}\shell"), ""));
    }
    out
}

fn backup_name(key: &str, name: &str) -> String {
    format!("{key}|{name}")
}

pub fn enable(reg: &mut impl Registry, exe: &str) -> Result<(), String> {
    // Start from a clean slate, so an older, wider setup shrinks to this one.
    disable(reg)?;
    let mut wanted = values(exe);
    wanted.extend(directory_values(reg, exe));
    for (key, name, data) in wanted {
        let slot = backup_name(&key, name);
        // Keep the first saved state: re-enabling must not overwrite it with ours.
        if reg.get(BACKUP, &slot).is_none() {
            let previous = reg.get(&key, name).map_or("-".into(), |v| format!("={v}"));
            reg.set(BACKUP, &slot, &previous)?;
        }
        reg.set(&key, name, &data)?;
    }
    Ok(())
}

pub fn disable(reg: &mut impl Registry) -> Result<(), String> {
    for (key, name) in touched() {
        let slot = backup_name(&key, name);
        if let Some(saved) = reg.get(BACKUP, &slot) {
            match saved.strip_prefix('=') {
                Some(previous) => reg.set(&key, name, previous)?,
                None => reg.delete_value(&key, name),
            }
            reg.delete_value(BACKUP, &slot);
        } else {
            // Clean up orphaned overrides even if the backup slot is missing
            // (e.g. after AV quarantine or a failed update).
            let mut cleaned = false;
            if name.is_empty() {
                if reg
                    .get(&key, "")
                    .is_some_and(|v| v.to_lowercase().contains("fuckwindowsexplorer"))
                {
                    reg.delete_value(&key, "");
                    reg.delete_value(&key, "DelegateExecute");
                    cleaned = true;
                }
            } else if name == "DelegateExecute"
                && reg.get(&key, "DelegateExecute").is_some_and(|v| v.is_empty())
            {
                let def = reg.get(&key, "");
                let is_ours_or_broken = match def.as_deref() {
                    None => true,
                    Some(v) => {
                        let lower = v.to_lowercase();
                        lower.contains("fuckwindowsexplorer")
                            || lower == r"%systemroot%\explorer.exe"
                    }
                };
                if is_ours_or_broken {
                    reg.delete_value(&key, "DelegateExecute");
                    if def
                        .as_deref()
                        .is_some_and(|v| v.eq_ignore_ascii_case(r"%SystemRoot%\Explorer.exe"))
                    {
                        reg.delete_value(&key, "");
                    }
                    cleaned = true;
                }
            }
            if !cleaned {
                continue;
            }
        }
        // Tidy the keys we may have created, deepest first.
        let mut path = key.as_str();
        while path.matches('\\').count() >= 1 && path != "Classes" {
            reg.delete_if_empty(path);
            path = path
                .rsplit_once('\\')
                .map_or("Classes", |(parent, _)| parent);
        }
    }
    reg.delete_if_empty(BACKUP);
    reg.delete_if_empty("fuckwindowsexplorer");
    Ok(())
}

pub fn is_enabled(reg: &impl Registry) -> bool {
    reg.get(&format!(r"{WIN_E}\shell\opennewwindow\command"), "")
        .is_some_and(|c| c.to_lowercase().contains("fuckwindowsexplorer"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default, Clone, PartialEq, Debug)]
    struct Fake(BTreeMap<(String, String), String>);

    impl Registry for Fake {
        fn get(&self, key: &str, name: &str) -> Option<String> {
            self.0.get(&(key.into(), name.into())).cloned()
        }
        fn set(&mut self, key: &str, name: &str, data: &str) -> Result<(), String> {
            self.0.insert((key.into(), name.into()), data.into());
            Ok(())
        }
        fn delete_value(&mut self, key: &str, name: &str) {
            self.0.remove(&(key.into(), name.into()));
        }
        fn delete_if_empty(&mut self, _key: &str) {}
    }

    const EXE: &str = r"C:\b\fuckwindowsexplorer.exe";

    #[test]
    fn disable_restores_what_was_there() {
        let mut reg = Fake::default();
        reg.set(r"Classes\Folder\shell\open\command", "", "other")
            .unwrap();
        let before = reg.clone();
        enable(&mut reg, r"C:\a\fuckwindowsexplorer.exe").unwrap();
        // Enabling again (after a move) keeps the original as the backup.
        enable(&mut reg, EXE).unwrap();
        assert!(is_enabled(&reg));
        assert_eq!(
            reg.get(r"Classes\Folder\shell\open\command", "").unwrap(),
            r#""C:\b\fuckwindowsexplorer.exe" "%1""#
        );
        disable(&mut reg).unwrap();
        assert_eq!(reg, before);
        assert!(!is_enabled(&reg));
    }

    #[test]
    fn someone_elses_directory_verb_is_left_alone() {
        let mut reg = Fake::default();
        reg.set(r"Classes\Directory\shell", "", "openinfiles")
            .unwrap();
        let before = reg.clone();
        enable(&mut reg, EXE).unwrap();
        assert_eq!(
            reg.get(r"Classes\Directory\shell", "").unwrap(),
            "openinfiles"
        );
        assert!(reg
            .get(r"Classes\Directory\shell\open\command", "")
            .is_none());
        disable(&mut reg).unwrap();
        assert_eq!(reg, before);
    }

    #[test]
    fn drives_are_never_written() {
        let mut reg = Fake::default();
        enable(&mut reg, EXE).unwrap();
        assert!(reg.0.keys().all(|(k, _)| !k.contains("Drive")));
    }

    #[test]
    fn disable_cleans_orphaned_keys_without_backup() {
        let mut reg = Fake::default();
        reg.set(
            r"Classes\Folder\shell\open\command",
            "",
            r"%SystemRoot%\Explorer.exe",
        )
        .unwrap();
        reg.set(r"Classes\Folder\shell\open\command", "DelegateExecute", "")
            .unwrap();
        reg.set(
            &format!(r"{WIN_E}\shell\opennewwindow\command"),
            "",
            r#""C:\old\fuckwindowsexplorer.exe""#,
        )
        .unwrap();
        disable(&mut reg).unwrap();
        assert!(reg.get(r"Classes\Folder\shell\open\command", "").is_none());
        assert!(reg
            .get(r"Classes\Folder\shell\open\command", "DelegateExecute")
            .is_none());
        assert!(!is_enabled(&reg));
    }
}
