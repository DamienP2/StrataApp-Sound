//! Le journal de diffusion : chaque cartouche passée à l'antenne (sa régie, son heure, ce qu'elle a
//! joué, le poste et la personne qui l'ont lancée), une ligne JSON par cartouche dans
//! `journal.jsonl`. Gardé 90 jours.
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// Ce qui est gardé.
const KEEP_MS: u64 = 90 * 86_400_000;
const MAX: usize = 100_000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    /// Son départ (ms depuis 1970).
    pub at: u64,
    pub room: String,
    pub page: String,
    pub page_name: String,
    pub slot: usize,
    pub cart: String,
    pub name: String,
    /// Ce qu'elle a joué (ms, pauses non comprises).
    pub dur_ms: u64,
    pub station: String,
    pub user: String,
    /// `ui`, `api`, `osc` ou `chain` (à la fin d'une autre).
    pub by: String,
}

pub struct Journal {
    file: PathBuf,
    list: Mutex<VecDeque<Entry>>,
}

impl Journal {
    pub fn open(dir: &Path) -> Journal {
        let file = dir.join("journal.jsonl");
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let all: Vec<Entry> = text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let since = crate::library::now_ms().saturating_sub(KEEP_MS);
        let mut list: VecDeque<Entry> = all.iter().filter(|e| e.at >= since).cloned().collect();
        while list.len() > MAX {
            list.pop_front();
        }
        let j = Journal {
            file,
            list: Mutex::new(list),
        };
        if j.list.lock().unwrap().len() != text.lines().count() {
            j.rewrite();
        }
        j
    }

    fn rewrite(&self) {
        let l = self.list.lock().unwrap();
        let mut out = String::new();
        for e in l.iter() {
            out.push_str(&serde_json::to_string(e).unwrap_or_default());
            out.push('\n');
        }
        let tmp = self.file.with_extension("jsonl.tmp");
        if let Err(e) = std::fs::write(&tmp, out).and_then(|_| std::fs::rename(&tmp, &self.file)) {
            tracing::warn!("journal: {e}");
        }
    }

    pub fn add(&self, e: Entry) {
        let line = serde_json::to_string(&e).unwrap_or_default();
        let mut l = self.list.lock().unwrap();
        l.push_back(e);
        if l.len() > MAX {
            l.pop_front();
        }
        let res = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.file)
            .and_then(|mut f| writeln!(f, "{line}"));
        if let Err(e) = res {
            tracing::warn!("journal: {e}");
        }
    }

    /// Les cartouches passées entre `from` et `to` (ms depuis 1970), les plus récentes d'abord.
    pub fn list(&self, from: u64, to: u64, limit: usize) -> Vec<Entry> {
        self.list
            .lock()
            .unwrap()
            .iter()
            .rev()
            .filter(|e| e.at >= from && e.at < to)
            .take(limit)
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_and_prunes() {
        let dir = std::env::temp_dir().join(format!("sound-journal-{}", crate::pages::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = crate::library::now_ms();
        let old = Entry {
            at: now - KEEP_MS - 1000,
            name: "Vieux".into(),
            ..Entry::default()
        };
        std::fs::write(
            dir.join("journal.jsonl"),
            format!("{}\nnot json\n", serde_json::to_string(&old).unwrap()),
        )
        .unwrap();
        let j = Journal::open(&dir);
        assert!(j.list(0, u64::MAX, 10).is_empty());
        for (k, name) in ["Générique", "Virgule"].iter().enumerate() {
            j.add(Entry {
                at: now + k as u64,
                name: name.to_string(),
                dur_ms: 4000,
                ..Entry::default()
            });
        }
        let l = Journal::open(&dir).list(0, u64::MAX, 10);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].name, "Virgule");
        assert_eq!(j.list(now + 1, u64::MAX, 10).len(), 1);
        assert_eq!(j.list(0, u64::MAX, 1).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
