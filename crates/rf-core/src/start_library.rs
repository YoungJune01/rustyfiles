//! The saved All apps layout is plain data so a settings file can be read on Linux, too.
//! Windows-only shortcut validation and app discovery live in rf-win.

use std::collections::BTreeMap;

/// Folder names by case-insensitive app ID.
pub type Assignments = BTreeMap<String, String>;

/// The All apps layout belongs to rustyfiles after the first import. Hidden entries keep their folder for when they are restored.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Library {
    /// Whether the user already has a snapshot of the Windows folder layout (including older previews).
    pub initialized: bool,
    pub folders: Assignments,
    hidden: std::collections::BTreeSet<String>,
    pub shortcuts: Vec<std::path::PathBuf>,
}

impl Library {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn import_windows_folders(&mut self, defaults: Assignments) {
        if self.initialized || defaults.is_empty() {
            return;
        }
        for (id, name) in defaults {
            // An existing assignment (including an explicit move back to the root) takes precedence over Windows.
            self.folders.entry(id).or_insert(name);
        }
        self.folders.retain(|_, name| !name.trim().is_empty());
        self.initialized = true;
    }

    pub fn folder_of(&self, id: &str) -> Option<&str> {
        self.folders.get(&id.to_lowercase()).map(String::as_str).filter(|s| !s.trim().is_empty())
    }

    pub fn move_to(&mut self, id: &str, name: Option<&str>) {
        let id = id.to_lowercase();
        if let Some(name) = name.map(str::trim).filter(|s| !s.is_empty()) {
            let folded = name.to_lowercase();
            let name = self.folders.values().find(|s| s.to_lowercase() == folded).map_or_else(|| name.to_owned(), Clone::clone);
            self.folders.insert(id, name);
        } else if !self.initialized && self.folders.contains_key(&id) {
            // Keep this deliberate move when the user later imports Windows folders.
            self.folders.insert(id, String::new());
        } else {
            self.folders.remove(&id);
        }
    }

    pub fn rename(&mut self, old: &str, new: &str) -> bool {
        let new = new.trim();
        let (from, to) = (old.to_lowercase(), new.to_lowercase());
        if new.is_empty() || (from != to && self.folders.values().any(|name| name.to_lowercase() == to)) {
            return false;
        }
        let mut found = false;
        for name in self.folders.values_mut().filter(|name| name.to_lowercase() == from) {
            *name = new.to_owned();
            found = true;
        }
        found
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.contains(&id.to_lowercase())
    }

    pub fn hide(&mut self, id: &str) {
        self.hidden.insert(id.to_lowercase());
    }

    pub fn restore(&mut self, id: &str) {
        self.hidden.remove(&id.to_lowercase());
    }
}
