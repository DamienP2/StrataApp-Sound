//! Une page dans un fichier (`matinale.strata-page`) : un tar, avec `page.json` (la page, les
//! groupes de ses cartouches, ses sons) puis chaque son tel que la bibliothèque le garde (WAV
//! stéréo 48 kHz, float). Écrit pendant qu'il est envoyé, sans fichier provisoire. À l'import, un
//! son déjà dans la bibliothèque (le même, à l'échantillon près) n'y est pas ajouté.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io::{Read, Write},
    path::{Path, PathBuf},
};

use crate::{
    library::{self, Scan},
    mixer::Group,
    pages::{self, Page, LAYOUTS},
    App,
};

const NOT_ONE: &str = "this is not a Sound page";
const FORMAT: u32 = 1;
/// `page.json` au plus.
const INDEX: u64 = 4 << 20;

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Index {
    format: u32,
    page: Page,
    groups: Vec<Group>,
    sounds: Vec<Item>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Item {
    id: String,
    name: String,
    file: String,
}

/// Une page prête à partir.
pub struct Export {
    index: Vec<u8>,
    files: Vec<(String, std::fs::File, u64)>,
}

impl Export {
    pub fn new(s: &App, id: &str) -> Result<(Export, String), String> {
        let page = s.pages.get(id).ok_or("no such page")?;
        let mut groups = s.pages.groups();
        groups.retain(|g| page.carts.iter().any(|c| c.group == g.id));
        let (mut sounds, mut files) = (Vec::<Item>::new(), Vec::new());
        for c in &page.carts {
            if sounds.iter().any(|x| x.id == c.sound) {
                continue;
            }
            let Some(snd) = s.lib.get(&c.sound) else {
                continue;
            };
            let f =
                std::fs::File::open(s.lib.path(&snd)).map_err(|e| format!("{} : {e}", snd.name))?;
            let size = f.metadata().map_err(|e| e.to_string())?.len();
            let file = format!("sounds/{}.wav", sounds.len() + 1);
            files.push((file.clone(), f, size));
            sounds.push(Item {
                id: snd.id,
                name: snd.name,
                file,
            });
        }
        let name = format!("{}.strata-page", page.id);
        let index = serde_json::to_vec_pretty(&Index {
            format: FORMAT,
            page,
            groups,
            sounds,
        })
        .map_err(|e| e.to_string())?;
        Ok((Export { index, files }, name))
    }

    /// La taille du fichier : par blocs de 512 octets, un en-tête chacun, deux blocs vides.
    pub fn len(&self) -> u64 {
        let one = |n: u64| 512 + n.div_ceil(512) * 512;
        let files: u64 = self.files.iter().map(|f| one(f.2)).sum();
        one(self.index.len() as u64) + files + 1024
    }

    pub fn write(self, w: impl Write) -> std::io::Result<()> {
        let mut t = tar::Builder::new(w);
        let head = |size: u64| {
            let mut h = tar::Header::new_gnu();
            h.set_size(size);
            h.set_mode(0o644);
            h
        };
        let mut h = head(self.index.len() as u64);
        t.append_data(&mut h, "page.json", self.index.as_slice())?;
        for (name, f, size) in self.files {
            t.append_data(&mut head(size), name, f.take(size))?;
        }
        t.into_inner()?.flush()
    }
}

/// Des fichiers provisoires, effacés quoi qu'il arrive.
struct Temps(Vec<PathBuf>);

impl Drop for Temps {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Deux fichiers ont-ils les mêmes octets ?
fn same(a: &Path, b: &Path) -> std::io::Result<bool> {
    let (mut a, mut b) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
    if a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let (mut x, mut y) = (vec![0u8; 1 << 17], vec![0u8; 1 << 17]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        b.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

/// Fait une page d'un fichier exporté, par `who`, sur une régie (vide : toutes). `name` vide : le
/// sien. `limit` : la place des sons (0 : sans limite).
pub fn import(
    s: &App,
    who: &str,
    src: impl Read,
    name: &str,
    room: &str,
    limit: u64,
) -> Result<Page, String> {
    let no = |_| NOT_ONE.to_string();
    let mut tar = tar::Archive::new(src);
    let mut l = tar.entries().map_err(no)?;
    let first = l.next().ok_or(NOT_ONE)?.map_err(no)?;
    if first.path_bytes().as_ref() != b"page.json" {
        return Err(NOT_ONE.into());
    }
    let ix: Index = serde_json::from_reader(first.take(INDEX)).map_err(|_| NOT_ONE)?;
    if ix.format != FORMAT || !LAYOUTS.contains(&ix.page.layout.as_str()) {
        return Err(NOT_ONE.into());
    }
    let mut temps = Temps(Vec::new());
    // Les sons : leur identifiant dans le fichier, et ici.
    let mut ids: HashMap<String, String> = HashMap::new();
    let mut fresh: Vec<(PathBuf, String, String, Scan)> = Vec::new();
    for e in l {
        let mut e = e.map_err(no)?;
        let path = String::from_utf8_lossy(&e.path_bytes()).into_owned();
        let Some(it) = ix.sounds.iter().find(|x| x.file == path) else {
            continue;
        };
        if ids.contains_key(&it.id) {
            continue;
        }
        let id = pages::new_id();
        let tmp = s.lib.temp(&id);
        temps.0.push(tmp.clone());
        let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
        std::io::copy(&mut e, &mut f).map_err(|e| e.to_string())?;
        drop(f);
        let scan = library::scan(&tmp).ok_or(NOT_ONE)?;
        let twin = s
            .lib
            .list()
            .into_iter()
            .find(|x| x.frames == scan.frames && same(&tmp, &s.lib.path(x)).unwrap_or(false));
        if let Some(x) = twin {
            ids.insert(it.id.clone(), x.id);
        } else {
            ids.insert(it.id.clone(), id.clone());
            fresh.push((tmp, id, it.name.clone(), scan));
        }
    }
    // Un fichier coupé en route : rien n'est gardé.
    if ix.sounds.iter().any(|x| !ids.contains_key(&x.id)) {
        return Err(NOT_ONE.into());
    }
    let used: u64 = s.lib.list().iter().map(|x| x.size).sum();
    let more: u64 = fresh.iter().map(|x| library::size(x.3.frames)).sum();
    if limit > 0 && used + more > limit {
        return Err("the sound storage is full".into());
    }
    for (tmp, id, name, scan) in fresh {
        s.lib.adopt(&tmp, &id, &name, scan)?;
    }
    let groups = join(s, &ix.groups);
    let page = Page {
        name: name.trim().chars().take(40).collect(),
        room: room.into(),
        layout: ix.page.layout.clone(),
        ..Page::default()
    };
    s.pages
        .update_by(who, |l| fill(l, page, &ix.page, &ids, &groups))
}

/// Les groupes de la page, ici : celui du même nom, sinon le sien (s'il reste de la place).
fn join(s: &App, l: &[Group]) -> HashMap<String, String> {
    let mut here = s.pages.groups();
    let find = |here: &[Group], n: &str| {
        let n = n.trim().to_lowercase();
        here.iter()
            .find(|g| g.name.to_lowercase() == n)
            .map(|g| g.id.clone())
    };
    let new: Vec<Group> = l
        .iter()
        .filter(|g| find(&here, &g.name).is_none())
        .map(|g| Group {
            id: String::new(),
            ..g.clone()
        })
        .collect();
    if !new.is_empty() {
        let mut all = here.clone();
        all.extend(new);
        match s.set_groups(all) {
            Ok(l) => here = l,
            Err(e) => tracing::warn!("groups not imported: {e}"),
        }
    }
    l.iter()
        .filter_map(|g| Some((g.id.clone(), find(&here, &g.name)?)))
        .collect()
}

/// Ajoute la page : ses cartouches avec des identifiants d'ici.
fn fill(
    l: &mut Vec<Page>,
    mut page: Page,
    from: &Page,
    sounds: &HashMap<String, String>,
    groups: &HashMap<String, String>,
) -> Result<Page, String> {
    if page.name.is_empty() {
        page.name = from.name.trim().chars().take(40).collect();
    }
    if page.name.is_empty() {
        return Err(NOT_ONE.into());
    }
    let taken: Vec<&str> = l.iter().map(|p| p.id.as_str()).collect();
    page.id = pages::page_id(&page.name, &taken);
    let mut ids: HashMap<String, String> = HashMap::new();
    let slots = page.slots();
    for c in from.carts.iter().filter(|c| c.slot < slots) {
        let mut n = c.clone();
        n.id = pages::new_id();
        ids.insert(c.id.clone(), n.id.clone());
        n.sound = sounds.get(&c.sound).cloned().unwrap_or_default();
        n.group = groups.get(&c.group).cloned().unwrap_or_default();
        if !pages::keys().contains(&n.key) {
            n.key.clear();
        }
        page.put(n, String::new)?;
    }
    for c in &mut page.carts {
        if c.then.is_empty() || c.then == "next" {
            continue;
        }
        if let Some(id) = ids.get(&c.then) {
            c.then.clone_from(id);
        } else if !l.iter().any(|p| p.carts.iter().any(|x| x.id == c.then)) {
            // Une cartouche d'une autre page, inconnue ici.
            c.then.clear();
        }
    }
    l.push(page.clone());
    Ok(page)
}
