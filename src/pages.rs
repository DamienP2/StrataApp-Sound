//! Les pages de cartouches (`pages.json`) : chacune sa grille (6 × 4, 8 × 5 ou 4 × 3) et ses
//! cartouches, rangées par case. Une cartouche : un son de la bibliothèque, son début et sa fin,
//! ses fondus, son niveau, sa fin (Stop, Boucle, Suivante), sa touche et sa couleur.
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::mixer::End;

/// Les grilles.
pub const LAYOUTS: [&str; 3] = ["6x4", "8x5", "4x3"];
/// Les couleurs des cartouches.
pub const COLORS: [&str; 8] = ["r", "o", "y", "g", "t", "b", "v", "s"];

/// Les touches, dans l'ordre où elles sont données aux nouvelles cartouches.
pub fn keys() -> Vec<String> {
    (1..=12)
        .map(|i| format!("F{i}"))
        .chain((1..=9).chain([0]).map(|i| i.to_string()))
        .chain(('A'..='Z').map(String::from))
        .collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Cart {
    pub id: String,
    pub slot: usize,
    pub name: String,
    /// Le son de la bibliothèque.
    pub sound: String,
    pub color: String,
    /// La touche qui la lance (« F1 », « 1 », « A »), vide : aucune.
    pub key: String,
    pub start_ms: u64,
    /// La fin (None : celle du fichier).
    pub end_ms: Option<u64>,
    pub fade_in_ms: u64,
    pub fade_out_ms: u64,
    pub level_db: f32,
    pub end: End,
}

impl Default for Cart {
    fn default() -> Self {
        Cart {
            id: String::new(),
            slot: 0,
            name: String::new(),
            sound: String::new(),
            color: "b".into(),
            key: String::new(),
            start_ms: 0,
            end_ms: None,
            fade_in_ms: 0,
            fade_out_ms: 0,
            level_db: 0.0,
            end: End::Stop,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub layout: String,
    pub carts: Vec<Cart>,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            id: String::new(),
            name: String::new(),
            layout: LAYOUTS[0].into(),
            carts: Vec::new(),
        }
    }
}

impl Page {
    /// Le nombre de cases de sa grille.
    pub fn slots(&self) -> usize {
        let (c, r) = self.layout.split_once('x').unwrap_or(("6", "4"));
        c.parse::<usize>().unwrap_or(6) * r.parse::<usize>().unwrap_or(4)
    }

    pub fn cart(&self, slot: usize) -> Option<&Cart> {
        self.carts.iter().find(|c| c.slot == slot)
    }

    /// La cartouche qui suit une case (la prochaine case remplie de la grille).
    pub fn after(&self, slot: usize) -> Option<&Cart> {
        let n = self.slots();
        self.carts
            .iter()
            .filter(|c| c.slot > slot && c.slot < n && !c.sound.is_empty())
            .min_by_key(|c| c.slot)
    }

    /// La première touche libre.
    fn free_key(&self) -> String {
        keys()
            .into_iter()
            .find(|k| !self.carts.iter().any(|c| &c.key == k))
            .unwrap_or_default()
    }

    /// Pose une cartouche dans sa case (celle qui y était part) ; sa touche est retirée à une
    /// autre qui l'avait.
    pub fn put(&mut self, mut c: Cart, new_id: impl FnOnce() -> String) -> Result<Cart, String> {
        if c.slot >= self.slots() {
            return Err("no such slot".into());
        }
        let was = self.cart(c.slot).cloned();
        if c.id.is_empty() {
            c.id = was.as_ref().map(|w| w.id.clone()).unwrap_or_else(new_id);
        }
        c.name = c.name.trim().chars().take(60).collect();
        if !COLORS.contains(&c.color.as_str()) {
            c.color = "b".into();
        }
        c.level_db = if c.level_db.is_finite() {
            c.level_db.clamp(-60.0, 12.0)
        } else {
            0.0
        };
        if let Some(e) = c.end_ms {
            if e <= c.start_ms {
                c.end_ms = None;
            }
        }
        c.fade_in_ms = c.fade_in_ms.min(60_000);
        c.fade_out_ms = c.fade_out_ms.min(60_000);
        if c.key == "auto" {
            c.key = was.map(|w| w.key).unwrap_or_default();
            if c.key.is_empty() {
                self.carts.retain(|x| x.slot != c.slot);
                c.key = self.free_key();
            }
        } else if !c.key.is_empty() && !keys().contains(&c.key) {
            return Err("unknown key".into());
        }
        self.carts.retain(|x| x.slot != c.slot);
        if !c.key.is_empty() {
            for x in self.carts.iter_mut().filter(|x| x.key == c.key) {
                x.key.clear();
            }
        }
        self.carts.push(c.clone());
        self.carts.sort_by_key(|x| x.slot);
        Ok(c)
    }

    /// Échange deux cases.
    pub fn swap(&mut self, a: usize, b: usize) -> Result<(), String> {
        let n = self.slots();
        if a >= n || b >= n {
            return Err("no such slot".into());
        }
        for c in &mut self.carts {
            if c.slot == a {
                c.slot = b;
            } else if c.slot == b {
                c.slot = a;
            }
        }
        self.carts.sort_by_key(|x| x.slot);
        Ok(())
    }
}

pub struct Pages {
    file: PathBuf,
    list: Mutex<Vec<Page>>,
}

impl Pages {
    pub fn open(dir: &Path) -> Pages {
        let file = dir.join("pages.json");
        let mut list: Vec<Page> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        if list.is_empty() {
            list.push(Page {
                id: new_id(),
                name: "Page 1".into(),
                ..Page::default()
            });
        }
        Pages {
            file,
            list: Mutex::new(list),
        }
    }

    pub fn list(&self) -> Vec<Page> {
        self.list.lock().unwrap().clone()
    }

    pub fn get(&self, id: &str) -> Option<Page> {
        self.list
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.id == id)
            .cloned()
    }

    fn save(&self, l: &[Page]) -> Result<(), String> {
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(l).unwrap_or_default())
            .and_then(|_| std::fs::rename(&tmp, &self.file))
            .map_err(|e| e.to_string())
    }

    /// Change toute la liste (gardée).
    pub fn update<T>(
        &self,
        f: impl FnOnce(&mut Vec<Page>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut l = self.list.lock().unwrap();
        let mut next = l.clone();
        let out = f(&mut next)?;
        self.save(&next)?;
        *l = next;
        Ok(out)
    }

    /// Change une page.
    pub fn edit<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Page) -> Result<T, String>,
    ) -> Result<T, String> {
        self.update(|l| {
            let p = l.iter_mut().find(|p| p.id == id).ok_or("no such page")?;
            f(p)
        })
    }
}

/// Un identifiant neuf (l'heure en µs et un compteur, en base 36).
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_micros() as u64)
        .unwrap_or(0);
    let mut v = t.wrapping_mul(64) + N.fetch_add(1, Ordering::Relaxed) % 64;
    let mut s = Vec::new();
    while v > 0 {
        s.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(v % 36) as usize]);
        v /= 36;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cart(slot: usize, key: &str) -> Cart {
        Cart {
            slot,
            key: key.into(),
            sound: "s".into(),
            ..Cart::default()
        }
    }

    #[test]
    fn carts() {
        let mut p = Page::default();
        assert_eq!(p.slots(), 24);
        let a = p.put(cart(0, "auto"), new_id).unwrap();
        assert_eq!(a.key, "F1");
        let b = p.put(cart(1, "auto"), new_id).unwrap();
        assert_eq!(b.key, "F2");
        // La touche de « a » prise par une autre : « a » n'en a plus.
        let c = p.put(cart(5, "F1"), new_id).unwrap();
        assert_eq!(c.key, "F1");
        assert_eq!(p.cart(0).unwrap().key, "");
        assert!(p.put(cart(2, "F13"), new_id).is_err());
        assert!(p.put(cart(24, ""), new_id).is_err());
        // Remplacée dans sa case : même identifiant, même touche.
        let b2 = p.put(cart(1, "auto"), new_id).unwrap();
        assert_eq!((b2.id.as_str(), b2.key.as_str()), (b.id.as_str(), "F2"));
        assert_eq!(p.carts.len(), 3);
        assert_eq!(p.after(1).unwrap().slot, 5);
        assert!(p.after(5).is_none());
        p.swap(0, 7).unwrap();
        assert_eq!(p.cart(7).unwrap().id, a.id);
        assert!(p.cart(0).is_none());
        p.layout = "4x3".into();
        assert_eq!(p.slots(), 12);
        assert_eq!(p.after(5).unwrap().slot, 7);
        let mut bad = cart(3, "");
        bad.level_db = 40.0;
        bad.color = "pink".into();
        bad.start_ms = 500;
        bad.end_ms = Some(200);
        let x = p.put(bad, new_id).unwrap();
        assert_eq!((x.level_db, x.color.as_str(), x.end_ms), (12.0, "b", None));
    }
}
