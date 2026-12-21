use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
};
use suyan_core::{
    MixedLearningEntry,
    mixed_learning::{
        MAX_MIXED_LEARNING_ENTRIES, is_learnable_confirmation, load_mixed_learning_from,
        mixed_learning_path, normalize_learning_key, now_unix_secs, save_mixed_learning_to,
        sort_entries,
    },
};

// Engine and all sessions execute on one broker thread (same design as emoji::HISTORY).
// Keystrokes only read/update memory; persistence happens on idle maintenance and shutdown.
thread_local! {
    static MIXED_LEARNING: RefCell<MixedLearningStore> = RefCell::new(MixedLearningStore::new(None));
}

pub fn configure_mixed_learning(enabled: bool) {
    MIXED_LEARNING.with_borrow_mut(|store| store.configure(enabled));
}

pub fn reload_mixed_learning(enabled: bool) {
    MIXED_LEARNING.with_borrow_mut(|store| store.reload(enabled, mixed_learning_path()));
}

pub fn flush_mixed_learning() {
    MIXED_LEARNING.with_borrow_mut(MixedLearningStore::flush);
}

pub fn mixed_learning_dirty() -> bool {
    MIXED_LEARNING.with_borrow(|store| store.dirty)
}

pub(super) fn lookup(raw: &str) -> Vec<String> {
    MIXED_LEARNING.with_borrow_mut(|store| store.lookup(raw))
}

pub(super) fn record(raw: &str, text: &str) {
    MIXED_LEARNING.with_borrow_mut(|store| store.record(raw, text));
}

struct MixedLearningStore {
    path: Option<PathBuf>,
    entries: Option<HashMap<String, Vec<MixedLearningEntry>>>,
    total_count: usize,
    enabled: bool,
    dirty: bool,
}

impl MixedLearningStore {
    fn new(path: Option<PathBuf>) -> Self {
        Self {
            path,
            entries: None,
            total_count: 0,
            enabled: true,
            dirty: false,
        }
    }

    fn configure(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    fn reload(&mut self, enabled: bool, path: PathBuf) {
        self.enabled = enabled;
        self.path = Some(path);
        self.entries = None;
        self.total_count = 0;
        self.dirty = false;
    }

    fn ensure_loaded(&mut self) -> &mut HashMap<String, Vec<MixedLearningEntry>> {
        if self.entries.is_none() {
            let path = self.path.clone().unwrap_or_else(mixed_learning_path);
            let loaded = load_mixed_learning_from(&path);
            let mut map: HashMap<String, Vec<MixedLearningEntry>> = HashMap::new();
            let mut count = 0usize;
            for item in loaded {
                map.entry(item.key.clone()).or_default().push(item);
                count += 1;
            }
            self.total_count = count;
            self.entries = Some(map);
        }
        self.entries.as_mut().unwrap()
    }

    fn lookup(&mut self, raw: &str) -> Vec<String> {
        if !self.enabled {
            return Vec::new();
        }
        let key = normalize_learning_key(raw);
        if key.len() < 2 {
            return Vec::new();
        }
        let map = self.ensure_loaded();
        let Some(list) = map.get(&key) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(2);
        for item in list {
            if !out.contains(&item.text) {
                out.push(item.text.clone());
                if out.len() >= 2 {
                    break;
                }
            }
        }
        out
    }

    fn record(&mut self, raw: &str, text: &str) {
        if !self.enabled || !is_learnable_confirmation(raw, text) {
            return;
        }
        let key = normalize_learning_key(raw);
        let now = now_unix_secs();
        let added = {
            let map = self.ensure_loaded();
            let list = map.entry(key.clone()).or_default();
            let is_new = if let Some(existing) = list.iter_mut().find(|e| e.text == text) {
                existing.count = existing.count.saturating_add(1);
                existing.updated_at = now;
                false
            } else {
                list.push(MixedLearningEntry {
                    key,
                    text: text.to_owned(),
                    count: 1,
                    updated_at: now,
                });
                true
            };
            sort_entries(list);
            is_new
        };
        if added {
            self.total_count += 1;
        }

        if self.total_count > MAX_MIXED_LEARNING_ENTRIES {
            let map = self.entries.as_mut().unwrap();
            let mut all: Vec<MixedLearningEntry> = map.drain().flat_map(|(_, v)| v).collect();
            sort_entries(&mut all);
            all.truncate(MAX_MIXED_LEARNING_ENTRIES);
            let new_total = all.len();
            for item in all {
                map.entry(item.key.clone()).or_default().push(item);
            }
            self.total_count = new_total;
        }
        self.dirty = true;
    }

    fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(map) = &self.entries else {
            return;
        };
        let path = self.path.clone().unwrap_or_else(mixed_learning_path);
        let mut all: Vec<MixedLearningEntry> = map.values().flatten().cloned().collect();
        sort_entries(&mut all);
        self.dirty = save_mixed_learning_to(&path, &all).is_err();
    }
}

impl Drop for MixedLearningStore {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn store_learns_persists_disables_and_reloads() {
        let dir = std::env::temp_dir().join(format!(
            "suyan-engine-learning-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("mixed_learning.json");

        let mut store = MixedLearningStore::new(Some(file.clone()));
        store.record("jianchaRedis", "检查Redis");
        store.record("jiancharedis", "检查Redis");
        assert_eq!(store.lookup("jianchaRedis"), vec!["检查Redis"]);
        assert_eq!(store.lookup("jiancharedis"), vec!["检查Redis"]);
        store.flush();
        assert!(!store.dirty);

        // Reload simulates restart
        let mut restarted = MixedLearningStore::new(Some(file.clone()));
        assert_eq!(restarted.lookup("jiancharedis"), vec!["检查Redis"]);

        // Disabling stops both new records and boosting
        restarted.configure(false);
        restarted.record("MyVar", "MyVar");
        assert!(restarted.lookup("jiancharedis").is_empty());
        assert!(restarted.lookup("MyVar").is_empty());

        // Re-enabling sees old record only (disabled period did not add MyVar)
        restarted.configure(true);
        assert_eq!(restarted.lookup("jiancharedis"), vec!["检查Redis"]);
        assert!(restarted.lookup("MyVar").is_empty());

        // Non-learnable inputs ignored
        restarted.record("https://example.com", "https://example.com");
        assert!(restarted.lookup("https://example.com").is_empty());

        let _ = fs::remove_dir_all(&dir);
    }
}
