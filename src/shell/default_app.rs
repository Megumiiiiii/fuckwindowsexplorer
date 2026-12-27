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

fn values(exe: &str) -> Vec<(String, &'static str, String)> {
    let open = format!("\"{exe}\" \"%1\"");
    let mut out = Vec::new();
    for class in [r"Classes\Directory", r"Classes\Drive"] {
        let command = format!(r"{class}\shell\open\command");
        out.push((command.clone(), "", open.clone()));
        // An empty DelegateExecute stops the machine-wide COM handler winning.
        out.push((command, "DelegateExecute", String::new()));
        out.push((format!(r"{class}\shell"), "", "open".into()));
    }
    for verb in ["open", "explore"] {
        let command = format!(r"Classes\Folder\shell\{verb}\command");
        out.push((command.clone(), "", open.clone()));
        out.push((command, "DelegateExecute", String::new()));
    }
    let command = format!(r"{WIN_E}\shell\opennewwindow\command");
    out.push((command.clone(), "", format!("\"{exe}\"")));
    out.push((command, "DelegateExecute", String::new()));
    out
}

fn backup_name(key: &str, name: &str) -> String {
    format!("{key}|{name}")
}

pub fn enable(reg: &mut impl Registry, exe: &str) -> Result<(), String> {
    for (key, name, data) in values(exe) {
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
    // The exe path does not matter here, only which values we touch.
    for (key, name, _) in values("") {
        let slot = backup_name(&key, name);
        let Some(saved) = reg.get(BACKUP, &slot) else {
            continue;
        };
        match saved.strip_prefix('=') {
            Some(previous) => reg.set(&key, name, previous)?,
            None => reg.delete_value(&key, name),
        }
        reg.delete_value(BACKUP, &slot);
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

/// Switched on by an older version that did not take "Show in folder" yet.
pub fn needs_upgrade(reg: &impl Registry) -> bool {
    is_enabled(reg)
        && !reg
            .get(r"Classes\Folder\shell\open\command", "")
            .is_some_and(|c| c.to_lowercase().contains("fuckwindowsexplorer"))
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

    #[test]
    fn disable_restores_what_was_there() {
        let mut reg = Fake::default();
        reg.set(r"Classes\Directory\shell", "", "openinfiles")
            .unwrap();
        let before = reg.clone();
        enable(&mut reg, r"C:\a\fuckwindowsexplorer.exe").unwrap();
        // Enabling twice (e.g. after an update) keeps the original backup.
        enable(&mut reg, r"C:\b\fuckwindowsexplorer.exe").unwrap();
        assert!(is_enabled(&reg));
        assert_eq!(
            reg.get(r"Classes\Drive\shell\open\command", "").unwrap(),
            r#""C:\b\fuckwindowsexplorer.exe" "%1""#
        );
        disable(&mut reg).unwrap();
        assert_eq!(reg, before);
        assert!(!is_enabled(&reg));
    }

    #[test]
    fn an_older_setup_is_completed_and_still_undone_cleanly() {
        let mut reg = Fake::default();
        let exe = r"C:\a\fuckwindowsexplorer.exe";
        enable(&mut reg, exe).unwrap();
        let folder = r"Classes\Folder\shell\open\command";
        reg.delete_value(folder, "");
        assert!(needs_upgrade(&reg));
        enable(&mut reg, exe).unwrap();
        assert!(!needs_upgrade(&reg));
        disable(&mut reg).unwrap();
        assert!(reg.0.is_empty(), "{reg:?}");
    }
}
