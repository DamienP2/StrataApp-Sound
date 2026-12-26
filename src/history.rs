//! Annuler et rétablir : ce que chacun a changé aux pages et aux cartouches (créer, régler,
//! déplacer, retirer), pas à pas, depuis son poste. Un pas ne s'annule que si personne n'a rien
//! changé depuis à ce qu'il touche ; la fin d'une cartouche (LOOP, STOP) et le verrou, qui sont
//! de l'exploitation, n'en font pas partie. En mémoire seulement.
use std::collections::HashMap;

use crate::pages::{Cart, Page};

/// Le nombre de pas gardés par personne.
const KEEP: usize = 100;
const CHANGED: &str = "changed by someone else since";

/// Le nom, la grille et la régie d'une page.
type Look = (String, String, String);

#[derive(Clone, Debug)]
enum Change {
    Cart {
        page: String,
        slot: usize,
        was: Option<Box<Cart>>,
        now: Option<Box<Cart>>,
    },
    Look {
        page: String,
        was: Look,
        now: Look,
    },
    /// Une page créée (`was` vide) ou supprimée, et sa place.
    Page {
        at: usize,
        was: Option<Page>,
        now: Option<Page>,
    },
}

type Step = Vec<Change>;

fn look(p: &Page) -> Look {
    (p.name.clone(), p.layout.clone(), p.room.clone())
}

fn same(a: Option<&Cart>, b: Option<&Cart>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            *a == Cart {
                end: a.end,
                ..b.clone()
            }
        }
        (None, None) => true,
        _ => false,
    }
}

/// Ce qui a changé d'une liste à l'autre.
fn diff(a: &[Page], b: &[Page]) -> Step {
    let mut out = Vec::new();
    for (at, p) in a.iter().enumerate() {
        let Some(q) = b.iter().find(|q| q.id == p.id) else {
            out.push(Change::Page {
                at,
                was: Some(p.clone()),
                now: None,
            });
            continue;
        };
        if look(p) != look(q) {
            out.push(Change::Look {
                page: p.id.clone(),
                was: look(p),
                now: look(q),
            });
        }
        let mut slots: Vec<usize> = p.carts.iter().chain(&q.carts).map(|c| c.slot).collect();
        slots.sort_unstable();
        slots.dedup();
        for slot in slots {
            let (was, now) = (p.cart(slot), q.cart(slot));
            if was != now {
                out.push(Change::Cart {
                    page: p.id.clone(),
                    slot,
                    was: was.cloned().map(Box::new),
                    now: now.cloned().map(Box::new),
                });
            }
        }
    }
    for (at, q) in b.iter().enumerate() {
        if !a.iter().any(|p| p.id == q.id) {
            out.push(Change::Page {
                at,
                was: None,
                now: Some(q.clone()),
            });
        }
    }
    out
}

/// Le même pas, dans l'autre sens.
fn turn(step: &Step) -> Step {
    step.iter()
        .cloned()
        .map(|c| match c {
            Change::Cart {
                page,
                slot,
                was,
                now,
            } => Change::Cart {
                page,
                slot,
                was: now,
                now: was,
            },
            Change::Look { page, was, now } => Change::Look {
                page,
                was: now,
                now: was,
            },
            Change::Page { at, was, now } => Change::Page {
                at,
                was: now,
                now: was,
            },
        })
        .collect()
}

/// Refait un pas sur les pages : tout, ou rien. Rend la page à montrer.
fn apply(pages: &mut Vec<Page>, step: &Step) -> Result<String, String> {
    let mut l = pages.clone();
    let find = |l: &mut Vec<Page>, id: &str| -> Result<usize, String> {
        let k = l.iter().position(|p| p.id == id).ok_or(CHANGED)?;
        l[k].editable()?;
        Ok(k)
    };
    let mut show = String::new();
    // Les cartouches posées : leur page, leur case.
    let mut put: Vec<(String, usize)> = Vec::new();
    for c in step {
        match c {
            Change::Cart {
                page,
                slot,
                was,
                now,
            } => {
                let k = find(&mut l, page)?;
                let cur = l[k].cart(*slot).cloned();
                if !same(cur.as_ref(), was.as_deref()) {
                    return Err(CHANGED.into());
                }
                l[k].carts.retain(|x| x.slot != *slot);
                if let Some(n) = now {
                    let mut n = Cart::clone(n);
                    // LOOP ou STOP choisi depuis : gardé.
                    if let (Some(cur), Some(was)) = (&cur, was) {
                        if cur.end != was.end && cur.id == n.id {
                            n.end = cur.end;
                        }
                    }
                    l[k].carts.push(n);
                    l[k].carts.sort_by_key(|x| x.slot);
                    put.push((page.clone(), *slot));
                }
                show.clone_from(page);
            }
            Change::Look { page, was, now } => {
                let k = find(&mut l, page)?;
                if look(&l[k]) != *was {
                    return Err(CHANGED.into());
                }
                (l[k].name, l[k].layout, l[k].room) = now.clone();
                show.clone_from(page);
            }
            Change::Page { at, was, now } => {
                if let Some(w) = was {
                    let k = find(&mut l, &w.id)?;
                    let p = &l[k];
                    let kept = p.carts.len() == w.carts.len()
                        && w.carts.iter().all(|c| same(p.cart(c.slot), Some(c)));
                    if look(p) != look(w) || !kept {
                        return Err(CHANGED.into());
                    }
                    l.remove(k);
                }
                if let Some(n) = now {
                    if l.iter().any(|p| p.id == n.id) {
                        return Err(CHANGED.into());
                    }
                    l.insert((*at).min(l.len()), n.clone());
                    show.clone_from(&n.id);
                }
            }
        }
    }
    // Une touche donnée depuis à une autre cartouche lui reste.
    for (page, slot) in put {
        let Some(p) = l.iter_mut().find(|p| p.id == page) else {
            continue;
        };
        let key = p.cart(slot).map(|c| c.key.clone()).unwrap_or_default();
        let taken = p.carts.iter().any(|c| c.slot != slot && c.key == key);
        if !key.is_empty() && taken {
            if let Some(c) = p.carts.iter_mut().find(|c| c.slot == slot) {
                c.key.clear();
            }
        }
    }
    if l.is_empty() {
        return Err(CHANGED.into());
    }
    *pages = l;
    Ok(show)
}

/// Les pas de chacun : ceux à annuler, ceux à rétablir.
#[derive(Default)]
pub struct History {
    of: HashMap<String, (Vec<Step>, Vec<Step>)>,
}

impl History {
    /// Note ce que `who` vient de changer.
    pub fn note(&mut self, who: &str, a: &[Page], b: &[Page]) {
        let step = diff(a, b);
        if step.is_empty() {
            return;
        }
        let (undo, redo) = self.of.entry(who.to_string()).or_default();
        undo.push(step);
        redo.clear();
        if undo.len() > KEEP {
            undo.remove(0);
        }
    }

    /// Combien de pas à annuler, à rétablir.
    pub fn count(&self, who: &str) -> (usize, usize) {
        self.of.get(who).map_or((0, 0), |(u, r)| (u.len(), r.len()))
    }

    /// Annule (ou rétablit) le dernier pas. Celui qui ne peut plus l'être est oublié.
    pub fn go(&mut self, who: &str, back: bool, pages: &mut Vec<Page>) -> Result<String, String> {
        let (undo, redo) = self.of.entry(who.to_string()).or_default();
        let (from, to) = if back { (undo, redo) } else { (redo, undo) };
        let step = from.last().ok_or("nothing to undo")?;
        let out = apply(pages, &if back { turn(step) } else { step.clone() });
        match &out {
            Ok(_) => to.extend(from.pop()),
            Err(e) if e == CHANGED => {
                from.pop();
            }
            Err(_) => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::End;

    fn cart(slot: usize, id: &str, key: &str) -> Cart {
        Cart {
            slot,
            id: id.into(),
            key: key.into(),
            sound: "s".into(),
            ..Cart::default()
        }
    }

    fn page(id: &str, carts: Vec<Cart>) -> Page {
        Page {
            id: id.into(),
            name: id.into(),
            carts,
            ..Page::default()
        }
    }

    /// `who` change les pages.
    fn act(h: &mut History, who: &str, l: &mut Vec<Page>, f: impl FnOnce(&mut Vec<Page>)) {
        let was = l.clone();
        f(l);
        h.note(who, &was, l);
    }

    #[test]
    fn there_and_back() {
        let mut h = History::default();
        let mut l = vec![page("a", vec![cart(0, "x", "F1")]), page("b", vec![])];
        let first = l.clone();
        act(&mut h, "u", &mut l, |l| l[0].swap(0, 3).unwrap());
        act(&mut h, "u", &mut l, |l| {
            crate::pages::move_cart(l, ("a", 3), ("b", None)).unwrap();
        });
        act(&mut h, "u", &mut l, |l| l[1].name = "B".into());
        act(&mut h, "u", &mut l, |l| {
            l.remove(1);
        });
        act(&mut h, "u", &mut l, |l| l.insert(0, page("c", vec![])));
        let last = l.clone();
        assert_eq!(h.count("u"), (5, 0));
        assert_eq!(h.count("v"), (0, 0));
        for _ in 0..5 {
            h.go("u", true, &mut l).unwrap();
        }
        assert_eq!(l, first);
        assert!(h.go("u", true, &mut l).is_err());
        for _ in 0..5 {
            h.go("u", false, &mut l).unwrap();
        }
        assert_eq!(l, last);
        // Un pas de plus : rien à rétablir.
        h.go("u", true, &mut l).unwrap();
        act(&mut h, "u", &mut l, |l| l[0].name = "A".into());
        assert_eq!(h.count("u"), (5, 0));
    }

    #[test]
    fn never_over_someone_else() {
        let mut h = History::default();
        let mut l = vec![page("a", vec![cart(0, "x", "F1"), cart(1, "y", "F2")])];
        act(&mut h, "u", &mut l, |l| l[0].carts[0].name = "X".into());
        act(&mut h, "u", &mut l, |l| l[0].carts[1].name = "Y".into());
        act(&mut h, "v", &mut l, |l| l[0].carts[1].name = "Z".into());
        // Ce qu'un autre a changé depuis reste ; le pas d'avant s'annule encore.
        assert_eq!(h.go("u", true, &mut l), Err(CHANGED.into()));
        assert_eq!(l[0].carts[1].name, "Z");
        assert_eq!(h.go("u", true, &mut l), Ok("a".into()));
        assert_eq!(l[0].carts[0].name, "");
        // Une page verrouillée ne bouge pas, et le pas reste à annuler.
        l[0].locked = true;
        assert!(h.go("v", true, &mut l).unwrap_err().contains("locked"));
        l[0].locked = false;
        h.go("v", true, &mut l).unwrap();
        assert_eq!(l[0].carts[1].name, "Y");
    }

    #[test]
    fn what_is_live_stays() {
        let mut h = History::default();
        let mut l = vec![page("a", vec![cart(0, "x", "F1")])];
        act(&mut h, "u", &mut l, |l| l[0].carts[0].name = "X".into());
        // LOOP choisi à l'antenne : il ne gêne pas, et il reste.
        l[0].carts[0].end = End::Loop;
        h.go("u", true, &mut l).unwrap();
        assert_eq!(l[0].carts[0].name, "");
        assert_eq!(l[0].carts[0].end, End::Loop);
        // Retirée, puis sa touche donnée à une autre : elle revient sans touche.
        act(&mut h, "u", &mut l, |l| l[0].carts.clear());
        act(&mut h, "v", &mut l, |l| l[0].carts.push(cart(5, "z", "F1")));
        h.go("u", true, &mut l).unwrap();
        assert_eq!(l[0].cart(0).unwrap().key, "");
        assert_eq!(l[0].cart(5).unwrap().key, "F1");
    }
}
