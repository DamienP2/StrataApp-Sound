//! Les pages de cartouches (`pages.json`) : chacune sa grille (6 × 4, 8 × 5 ou 4 × 3), son verrou
//! antenne et ses cartouches, rangées par case. Une cartouche : un son de la bibliothèque, son
//! début et sa fin, ses fondus, son gain, sa fin (STOP, LOOP), la cartouche qu'elle lance à sa fin,
//! ce que fait un clic pendant sa lecture, sa touche et sa couleur. Une page a un identifiant
//! lisible, tiré de son nom à sa création (« journal-20h »), qui ne change plus.
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

use crate::{
    history::History,
    mixer::{Click, End, Group},
};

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
    /// Le gain (dB).
    pub level_db: f32,
    pub end: End,
    /// Ce que fait un clic pendant sa lecture.
    pub click: Click,
    /// La cartouche lancée à sa fin : vide (aucune), `next` (la suivante de la page) ou
    /// l'identifiant d'une cartouche.
    pub then: String,
    /// Son groupe (vide : aucun).
    pub group: String,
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
            click: Click::Stop,
            then: String::new(),
            group: String::new(),
        }
    }
}

impl Cart {
    /// L'ancienne fin « Suivante » : STOP, enchaînée sur la suivante.
    pub fn normalize(&mut self) {
        if self.end == End::Next {
            self.end = End::Stop;
            if self.then.is_empty() {
                self.then = "next".into();
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub layout: String,
    /// Le verrou antenne : ses cartouches ne se modifient plus (elles se lancent toujours).
    pub locked: bool,
    /// La régie à qui elle est ; vide : toutes.
    pub room: String,
    pub carts: Vec<Cart>,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            id: String::new(),
            name: String::new(),
            layout: LAYOUTS[0].into(),
            locked: false,
            room: String::new(),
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

    /// Une cartouche désignée de dehors (API, OSC) : son numéro de case (1 : en haut à gauche),
    /// sa touche (« F1 », « A ») ou son identifiant.
    pub fn find(&self, sel: &str) -> Option<&Cart> {
        let sel = sel.trim();
        if let Ok(n) = sel.parse::<usize>() {
            return n.checked_sub(1).and_then(|s| self.cart(s));
        }
        self.carts
            .iter()
            .find(|c| c.id == sel || (!c.key.is_empty() && c.key.eq_ignore_ascii_case(sel)))
    }

    /// Les cartouches modifiables (pas sous le verrou antenne).
    pub fn editable(&self) -> Result<(), String> {
        if self.locked {
            Err("this page is locked".into())
        } else {
            Ok(())
        }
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
        c.normalize();
        c.then = c.then.trim().to_string();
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

/// Déplace une cartouche : vers une case (celle qui y est prend sa place), ou la première libre
/// de la page. Elle garde son identifiant (ses enchaînements), et sa touche si elle est libre.
pub fn move_cart(
    l: &mut [Page],
    from: (&str, usize),
    to: (&str, Option<usize>),
) -> Result<usize, String> {
    let at = |l: &[Page], id: &str| l.iter().position(|p| p.id == id).ok_or("no such page");
    let (a, b) = (at(l, from.0)?, at(l, to.0)?);
    l[a].editable()?;
    l[b].editable()?;
    l[a].cart(from.1).ok_or("no such cart")?;
    let slot = match to.1 {
        Some(s) => s,
        None => (0..l[b].slots())
            .find(|s| l[b].cart(*s).is_none())
            .ok_or("this page is full")?,
    };
    if a == b {
        l[a].swap(from.1, slot)?;
        return Ok(slot);
    }
    if slot >= l[b].slots() {
        return Err("no such slot".into());
    }
    let mut take = |p: usize, s: usize| {
        let k = l[p].carts.iter().position(|c| c.slot == s)?;
        Some(l[p].carts.remove(k))
    };
    let moved = [(b, slot, take(a, from.1)), (a, from.1, take(b, slot))];
    for (p, s, c) in moved {
        let Some(mut c) = c else { continue };
        if l[p].carts.iter().any(|x| x.key == c.key) {
            c.key = l[p].free_key();
        }
        c.slot = s;
        l[p].carts.push(c);
        l[p].carts.sort_by_key(|x| x.slot);
    }
    Ok(slot)
}

/// Le nom d'une copie : « Matinale (2) », puis « Matinale (3) ».
fn copy_name(name: &str, l: &[Page]) -> String {
    let base = name
        .strip_suffix(')')
        .and_then(|n| n.rsplit_once(" ("))
        .filter(|(b, n)| !b.is_empty() && n.parse::<u32>().is_ok())
        .map_or(name, |x| x.0);
    let base: String = base.chars().take(34).collect();
    (2..)
        .map(|k| format!("{} ({k})", base.trim_end()))
        .find(|n| !l.iter().any(|p| &p.name == n))
        .unwrap_or_default()
}

/// Copie une page, à côté d'elle, sans son verrou. Ses enchaînements suivent dans la copie.
pub fn copy_page(l: &mut Vec<Page>, id: &str) -> Result<Page, String> {
    let k = l.iter().position(|p| p.id == id).ok_or("no such page")?;
    let mut p = l[k].clone();
    p.name = copy_name(&p.name, l);
    let taken: Vec<&str> = l.iter().map(|p| p.id.as_str()).collect();
    p.id = page_id(&p.name, &taken);
    p.locked = false;
    let ids: Vec<(String, String)> = p.carts.iter().map(|c| (c.id.clone(), new_id())).collect();
    for c in &mut p.carts {
        for (was, now) in &ids {
            if c.id == *was {
                c.id.clone_from(now);
                break;
            }
        }
        if let Some((_, now)) = ids.iter().find(|x| x.0 == c.then) {
            c.then.clone_from(now);
        }
    }
    l.insert(k + 1, p.clone());
    Ok(p)
}

/// Copie une cartouche dans la première case libre de sa page, avec une touche libre.
pub fn copy_cart(l: &mut [Page], page: &str, slot: usize) -> Result<Cart, String> {
    let p = l.iter_mut().find(|p| p.id == page).ok_or("no such page")?;
    p.editable()?;
    let mut c = p.cart(slot).ok_or("no such cart")?.clone();
    c.slot = (0..p.slots())
        .find(|s| p.cart(*s).is_none())
        .ok_or("this page is full")?;
    c.id = new_id();
    c.key = p.free_key();
    p.carts.push(c.clone());
    p.carts.sort_by_key(|x| x.slot);
    Ok(c)
}

/// Les groupes au plus.
const GROUPS: usize = 20;

fn write<T: Serialize + ?Sized>(file: &Path, l: &T) -> Result<(), String> {
    let tmp = file.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(l).unwrap_or_default())
        .and_then(|_| std::fs::rename(&tmp, file))
        .map_err(|e| e.to_string())
}

pub struct Pages {
    file: PathBuf,
    list: Mutex<Vec<Page>>,
    /// Les groupes de cartouches (`groups.json`).
    groups_file: PathBuf,
    groups: Mutex<Vec<Group>>,
    history: Mutex<History>,
}

impl Pages {
    pub fn open(dir: &Path) -> Pages {
        let file = dir.join("pages.json");
        let mut list: Vec<Page> = std::fs::read_to_string(&file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let before = list.clone();
        readable_ids(&mut list);
        for c in list.iter_mut().flat_map(|p| p.carts.iter_mut()) {
            c.normalize();
        }
        if list.is_empty() {
            list.push(Page {
                id: "page-1".into(),
                name: "Page 1".into(),
                ..Page::default()
            });
        }
        let pages = Pages {
            file,
            list: Mutex::new(list.clone()),
            groups: Mutex::new(
                std::fs::read_to_string(dir.join("groups.json"))
                    .ok()
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_default(),
            ),
            groups_file: dir.join("groups.json"),
            history: Mutex::default(),
        };
        if list != before && !before.is_empty() {
            if let Err(e) = pages.save(&list) {
                tracing::warn!("pages: {e}");
            }
        }
        pages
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

    /// Une page désignée de dehors (API, OSC) : son identifiant, son numéro (1 : la première) ou
    /// son nom.
    pub fn resolve(&self, sel: &str) -> Option<Page> {
        let sel = sel.trim();
        let l = self.list.lock().unwrap();
        l.iter()
            .find(|p| p.id == sel)
            .or_else(|| {
                sel.parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| l.get(n))
            })
            .or_else(|| l.iter().find(|p| slug(&p.name) == slug(sel)))
            .cloned()
    }

    /// Un son sert-il sur une page sous le verrou antenne ?
    pub fn locks(&self, sound: &str) -> bool {
        self.list
            .lock()
            .unwrap()
            .iter()
            .any(|p| p.locked && p.carts.iter().any(|c| c.sound == sound))
    }

    /// Une cartouche par son identifiant, et sa page.
    pub fn find_cart(&self, id: &str) -> Option<(Page, Cart)> {
        let l = self.list.lock().unwrap();
        l.iter().find_map(|p| {
            let c = p.carts.iter().find(|c| c.id == id)?;
            Some((p.clone(), c.clone()))
        })
    }

    /// La cartouche que lance celle d'une case à sa fin : (page, case).
    pub fn chain(&self, page: &str, slot: usize) -> Option<(String, usize)> {
        let p = self.get(page)?;
        let c = p.cart(slot)?;
        match c.then.as_str() {
            "" => None,
            "next" => p.after(slot).map(|n| (p.id.clone(), n.slot)),
            id => {
                let (p, c) = self.find_cart(id)?;
                (c.slot < p.slots() && !c.sound.is_empty()).then_some((p.id, c.slot))
            }
        }
    }

    fn save(&self, l: &[Page]) -> Result<(), String> {
        write(&self.file, l)
    }

    pub fn groups(&self) -> Vec<Group> {
        self.groups.lock().unwrap().clone()
    }

    /// Change les groupes ; un nouveau reçoit un identifiant.
    pub fn set_groups(&self, mut l: Vec<Group>) -> Result<Vec<Group>, String> {
        if l.len() > GROUPS {
            return Err("too many groups".into());
        }
        for g in &mut l {
            g.name = g.name.trim().chars().take(30).collect();
            if g.name.is_empty() {
                return Err("give a name".into());
            }
            if g.id.is_empty() {
                g.id = new_id();
            }
            g.duck_db = if g.duck_db.is_finite() {
                g.duck_db.clamp(-60.0, 0.0)
            } else {
                0.0
            };
        }
        let mut now = self.groups.lock().unwrap();
        write(&self.groups_file, &l)?;
        now.clone_from(&l);
        Ok(l)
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

    /// Change la liste, par quelqu'un qui pourra l'annuler.
    pub fn update_by<T>(
        &self,
        who: &str,
        f: impl FnOnce(&mut Vec<Page>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.update(|l| {
            let was = l.clone();
            let out = f(l)?;
            self.history.lock().unwrap().note(who, &was, l);
            Ok(out)
        })
    }

    pub fn edit_by<T>(
        &self,
        who: &str,
        id: &str,
        f: impl FnOnce(&mut Page) -> Result<T, String>,
    ) -> Result<T, String> {
        self.update_by(who, |l| {
            let p = l.iter_mut().find(|p| p.id == id).ok_or("no such page")?;
            f(p)
        })
    }

    /// Annule (ou rétablit) ce que `who` a changé en dernier ; rend la page à montrer.
    pub fn undo(&self, who: &str, back: bool) -> Result<String, String> {
        self.update(|l| self.history.lock().unwrap().go(who, back, l))
    }

    /// Combien de pas `who` peut annuler, et rétablir.
    pub fn steps(&self, who: &str) -> (usize, usize) {
        self.history.lock().unwrap().count(who)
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

/// Un nom en minuscules sans accents, des tirets entre les mots (« Journal 20h » → `journal-20h`) ;
/// vide s'il n'y a ni lettre ni chiffre.
pub fn slug(name: &str) -> String {
    let mut s = String::new();
    for c in name.chars() {
        let c = match c {
            'à' | 'â' | 'ä' | 'À' | 'Â' | 'Ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'î' | 'ï' | 'Î' | 'Ï' => 'i',
            'ô' | 'ö' | 'Ô' | 'Ö' => 'o',
            'ù' | 'û' | 'ü' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            c => c.to_ascii_lowercase(),
        };
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.is_empty() && !s.ends_with('-') {
            s.push('-');
        }
    }
    s.trim_end_matches('-').to_string()
}

/// L'identifiant d'une nouvelle page : tiré de son nom, différent de ceux déjà pris.
pub fn page_id(name: &str, taken: &[&str]) -> String {
    let mut base: String = slug(name).chars().take(40).collect();
    base = base.trim_end_matches('-').to_string();
    if base.is_empty() || base.parse::<usize>().is_ok() {
        base = format!("page-{base}").trim_end_matches('-').to_string();
    }
    let mut id = base.clone();
    let mut k = 2;
    while taken.contains(&id.as_str()) {
        id = format!("{base}-{k}");
        k += 1;
    }
    id
}

/// Un identifiant fait par `new_id` (une heure de 2020 à 2100 en base 36) ?
fn is_generated(id: &str) -> bool {
    let mut v: u128 = 0;
    for c in id.chars() {
        let Some(d) = c.to_digit(36).filter(|_| !c.is_ascii_uppercase()) else {
            return false;
        };
        v = v.saturating_mul(36).saturating_add(d as u128);
    }
    let us = v / 64;
    (1_577_836_800_000_000..4_102_444_800_000_000).contains(&us)
}

/// Les pages d'avant 0.2 (identifiants faits par `new_id`) prennent un identifiant lisible.
fn readable_ids(list: &mut [Page]) {
    let mut taken: Vec<String> = list
        .iter()
        .filter(|p| !is_generated(&p.id))
        .map(|p| p.id.clone())
        .collect();
    for p in list.iter_mut().filter(|p| is_generated(&p.id)) {
        let id = page_id(
            &p.name,
            &taken.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        taken.push(id.clone());
        p.id = id;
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
    fn a_cart_goes_to_another_page() {
        let page = |id: &str, carts: Vec<Cart>| Page {
            id: id.into(),
            carts,
            ..Page::default()
        };
        let named = |slot, key: &str, id: &str| Cart {
            id: id.into(),
            ..cart(slot, key)
        };
        let mut l = vec![
            page("a", vec![named(0, "F1", "x"), named(3, "F4", "y")]),
            page("b", vec![named(0, "F1", "z")]),
        ];
        // Sur la première case libre : même identifiant, une touche libre.
        assert_eq!(move_cart(&mut l, ("a", 0), ("b", None)), Ok(1));
        let x = l[1].cart(1).unwrap();
        assert_eq!((x.id.as_str(), x.key.as_str()), ("x", "F2"));
        assert!(l[0].cart(0).is_none());
        // Sur une case prise : les deux échangent leur place.
        assert_eq!(move_cart(&mut l, ("a", 3), ("b", Some(0))), Ok(0));
        assert_eq!(l[1].cart(0).unwrap().id, "y");
        assert_eq!(l[0].cart(3).unwrap().id, "z");
        // Dans la même page.
        assert_eq!(move_cart(&mut l, ("b", 0), ("b", Some(1))), Ok(1));
        assert_eq!(l[1].cart(0).unwrap().id, "x");
        assert!(move_cart(&mut l, ("a", 9), ("b", None)).is_err());
        assert!(move_cart(&mut l, ("a", 3), ("b", Some(99))).is_err());
        assert_eq!(l[0].carts.len(), 1);
        l[1].locked = true;
        assert!(move_cart(&mut l, ("a", 3), ("b", None)).is_err());
        l[1].locked = false;
        l[1].carts = (0..24).map(|s| cart(s, "")).collect();
        assert_eq!(
            move_cart(&mut l, ("a", 3), ("b", None)),
            Err("this page is full".into())
        );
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
        // Désignées de dehors : numéro de case (1 : la première), touche, identifiant.
        assert_eq!(p.find("8").unwrap().id, a.id);
        assert_eq!(p.find("f2").unwrap().id, b.id);
        assert_eq!(p.find(&c.id).unwrap().slot, 5);
        assert!(p.find("0").is_none() && p.find("Z").is_none());
        // L'ancienne « Suivante » : STOP enchaînée sur la suivante.
        let mut old = cart(9, "");
        old.end = End::Next;
        let x = p.put(old, new_id).unwrap();
        assert_eq!((x.end, x.then.as_str()), (End::Stop, "next"));
        p.locked = true;
        assert!(p.editable().is_err());
    }

    #[test]
    fn ids_and_chains() {
        assert_eq!(slug("Journal 20h"), "journal-20h");
        assert_eq!(slug("  Élections / Sport "), "elections-sport");
        assert_eq!(page_id("Journal 20h", &["journal-20h"]), "journal-20h-2");
        assert_eq!(page_id("…", &[]), "page");
        assert_eq!(page_id("2", &[]), "page-2");
        assert!(is_generated(&new_id()));
        assert!(!is_generated("journal-20h") && !is_generated("sport"));
        let dir = std::env::temp_dir().join(format!("sound-pages-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = Page {
            id: new_id(),
            name: "Journal 20h".into(),
            ..Page::default()
        };
        let mut x = cart(0, "F1");
        x.end = End::Next;
        a.put(x, || "c1".into()).unwrap();
        a.put(cart(2, "F2"), || "c2".into()).unwrap();
        let mut y = cart(3, "F3");
        y.then = "c9".into();
        a.put(y, || "c3".into()).unwrap();
        let mut b = Page {
            id: "beds".into(),
            name: "Beds".into(),
            ..Page::default()
        };
        b.put(cart(4, ""), || "c9".into()).unwrap();
        std::fs::write(
            dir.join("pages.json"),
            serde_json::to_vec(&vec![a, b]).unwrap(),
        )
        .unwrap();
        // Relue : un identifiant lisible, gardé ; l'ancienne « Suivante » enchaînée.
        let pages = Pages::open(&dir);
        let l = pages.list();
        assert_eq!(
            (l[0].id.as_str(), l[1].id.as_str()),
            ("journal-20h", "beds")
        );
        assert_eq!(Pages::open(&dir).list(), l);
        assert_eq!(
            pages.chain("journal-20h", 0),
            Some(("journal-20h".into(), 2))
        );
        assert_eq!(pages.chain("journal-20h", 2), None);
        assert_eq!(pages.chain("journal-20h", 3), Some(("beds".into(), 4)));
        assert_eq!(pages.resolve("2").unwrap().id, "beds");
        assert_eq!(pages.resolve("Journal 20H").unwrap().id, "journal-20h");
        assert!(pages.resolve("3").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn copies() {
        let mut a = Page {
            id: "matinale".into(),
            name: "Matinale".into(),
            locked: true,
            ..Page::default()
        };
        a.carts = vec![cart(0, "F1"), cart(2, "F2")];
        a.carts[0].id = "x".into();
        a.carts[1].id = "y".into();
        a.carts[0].then = "y".into();
        a.carts[1].then = "ailleurs".into();
        let mut l = vec![a, Page::default()];
        assert!(copy_cart(&mut l, "matinale", 0).is_err());
        let b = copy_page(&mut l, "matinale").unwrap();
        assert_eq!(
            (b.name.as_str(), l[1].id.as_str()),
            ("Matinale (2)", "matinale-2")
        );
        assert!(!b.locked && b.carts[0].id != "x");
        assert_eq!(b.carts[0].then, b.carts[1].id);
        assert_eq!(b.carts[1].then, "ailleurs");
        assert_eq!(
            copy_page(&mut l, "matinale-2").unwrap().name,
            "Matinale (3)"
        );
        let c = copy_cart(&mut l, "matinale-2", 2).unwrap();
        assert_eq!((c.slot, c.key.as_str()), (1, "F3"));
        for _ in 0..21 {
            copy_cart(&mut l, "matinale-2", 2).unwrap();
        }
        assert!(copy_cart(&mut l, "matinale-2", 2)
            .unwrap_err()
            .contains("full"));
    }
}
