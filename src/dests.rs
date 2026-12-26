//! Les destinations du Core que les régies alimentent : le Core donne ses sorties à chaque régie
//! (son canal, `/strata/outputs` : Réglages › Sound › Sorties), la régie leur donne son flux MXL ;
//! une sortie quittée est rendue. Revu toutes les 3 s contre ce que dit le Core (un Core relancé,
//! une destination changée, tout revient seul).
//!
//! Avant les canaux, la sortie d'une régie se choisissait ici (`Conf::output`) : elle le reste tant
//! que le Core ne l'a pas reprise (`/strata/outputs` la lui dit), rien ne change à l'antenne.
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use serde_json::{json, Value};

use crate::App;

#[derive(Default)]
pub struct Dests {
    started: Mutex<BTreeSet<String>>,
    /// Destination → la régie qui la prend, d'après la dernière lecture du Core.
    held: Mutex<BTreeMap<String, String>>,
    wake: (Mutex<bool>, Condvar),
}

/// La régie de chaque destination : celle que dit le Core (`channel`) ; sans canal (réservée
/// avant les canaux), celle dont c'était la sortie. `rooms` : chaque régie et sa sortie d'avant.
pub fn held(listed: &[Value], rooms: &[(String, String)]) -> BTreeMap<String, String> {
    listed
        .iter()
        .filter_map(|d| {
            let id = d["id"].as_str()?;
            let ch = d["channel"].as_str().unwrap_or("");
            let r = if ch.is_empty() {
                rooms.iter().find(|(_, o)| o == id)
            } else {
                rooms.iter().find(|(r, _)| r == ch)
            }?;
            Some((id.to_string(), r.0.clone()))
        })
        .collect()
}

/// `GET /strata/outputs` : les régies, chacune un canal du Core ; `outputs` : sa sortie d'avant,
/// que le Core reprend ; `flow` : le flux de la régie (son son : `<flux>/audio`), une source pour les
/// autres plugins.
pub fn channels(app: &App) -> Value {
    let flows = app.flows();
    let l: Vec<Value> = app
        .room_outputs()
        .into_iter()
        .map(|(room, o)| {
            let before: Vec<String> = if o.is_empty() { vec![] } else { vec![o] };
            json!({ "id": room, "name": room, "many": true, "outputs": before, "flow": flows.get(&room) })
        })
        .collect();
    json!({ "channels": l })
}

impl Dests {
    /// Revoir maintenant (une sortie a changé).
    pub fn poke(&self) {
        *self.wake.0.lock().unwrap() = true;
        self.wake.1.notify_all();
    }

    fn wait(&self) {
        let g = self.wake.0.lock().unwrap();
        let (mut g, _) = self
            .wake
            .1
            .wait_timeout_while(g, Duration::from_secs(3), |w| !*w)
            .unwrap();
        *g = false;
    }

    /// La régie a-t-elle une sortie.
    pub fn has(&self, room: &str) -> bool {
        self.held.lock().unwrap().values().any(|r| r == room)
    }

    /// Les sorties d'une régie.
    pub fn outputs_of(&self, room: &str) -> Vec<String> {
        let h = self.held.lock().unwrap();
        h.iter()
            .filter(|(_, r)| *r == room)
            .map(|(d, _)| d.clone())
            .collect()
    }

    fn reconcile(&self, app: &App) {
        let listed = match app.core.destinations() {
            Ok(l) => l,
            Err(e) => {
                tracing::debug!("destinations of the Core: {e}");
                return;
            }
        };
        let h = held(&listed, &app.room_outputs());
        // Les destinations voulues : leur id dans le Core, le flux à envoyer.
        let flows = app.flows();
        let want: BTreeMap<String, String> = h
            .iter()
            .filter_map(|(d, r)| Some((d.clone(), flows.get(r)?.clone())))
            .collect();
        *self.held.lock().unwrap() = h;
        let ours = format!("{}/", app.app_id);
        let source_of = |id: &str| {
            listed
                .iter()
                .find(|d| d["id"] == id)
                .map(|d| d["source"].as_str().unwrap_or("").to_string())
        };
        for (id, flow) in &want {
            match source_of(id) {
                None => {
                    self.started.lock().unwrap().remove(id);
                }
                Some(src) if &src == flow && self.started.lock().unwrap().contains(id) => {}
                Some(_) => match app.core.start_destination(id, flow) {
                    Ok(()) => {
                        tracing::info!("{flow} sent to the destination {id} of the Core");
                        self.started.lock().unwrap().insert(id.clone());
                    }
                    Err(e) => tracing::warn!("destination {id}: {e}"),
                },
            }
        }
        let gone: Vec<String> = listed
            .iter()
            .filter_map(|d| {
                let id = d["id"].as_str()?;
                let src = d["source"].as_str().unwrap_or("");
                let mine = self.started.lock().unwrap().contains(id) || src.starts_with(&ours);
                (mine && !want.contains_key(id) && !src.is_empty()).then(|| id.to_string())
            })
            .collect();
        for id in gone {
            match app.core.stop_destination(&id) {
                Ok(()) => {
                    tracing::info!("the destination {id} of the Core given back");
                    self.started.lock().unwrap().remove(&id);
                }
                Err(e) => tracing::warn!("destination {id}: {e}"),
            }
        }
    }

    pub fn run(app: Arc<App>) {
        loop {
            app.dests.reconcile(&app);
            app.dests.wait();
        }
    }

    /// Toutes rendues (Sound s'arrête).
    pub fn give_back_all(&self, app: &App) {
        let ids: Vec<String> = self.started.lock().unwrap().iter().cloned().collect();
        for id in ids {
            let _ = app.core.stop_destination(&id);
        }
        self.started.lock().unwrap().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_by_channel_then_by_the_old_output() {
        let rooms = vec![
            ("Régie A".to_string(), "2110:a".to_string()),
            ("Régie B".to_string(), String::new()),
        ];
        let listed = vec![
            json!({ "id": "2110:a", "channel": "" }),
            json!({ "id": "2110:b", "channel": "Régie B" }),
            json!({ "id": "2110:c", "channel": "Régie B" }),
            json!({ "id": "2110:d", "channel": "Régie Z" }),
        ];
        let h = held(&listed, &rooms);
        assert_eq!(h.get("2110:a").map(String::as_str), Some("Régie A"));
        assert_eq!(h.get("2110:c").map(String::as_str), Some("Régie B"));
        assert_eq!(h.len(), 3);
        let h = held(&[json!({ "id": "2110:a", "channel": "Régie B" })], &rooms);
        assert_eq!(h.get("2110:a").map(String::as_str), Some("Régie B"));
    }
}
