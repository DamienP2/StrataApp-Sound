//! Les destinations du Core que les régies alimentent : chaque régie avec une sortie lui donne
//! son flux MXL ; une sortie quittée est rendue. Revu toutes les 3 s contre ce que dit le Core
//! (un Core relancé, une destination changée, tout revient seul).
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Condvar, Mutex},
    time::Duration,
};

use crate::App;

#[derive(Default)]
pub struct Dests {
    started: Mutex<BTreeSet<String>>,
    wake: (Mutex<bool>, Condvar),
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

    fn reconcile(&self, app: &App) {
        // Les destinations voulues : leur id dans le Core, le flux à envoyer.
        let want: BTreeMap<String, String> = app.outputs().into_iter().collect();
        let listed = match app.core.destinations() {
            Ok(l) => l,
            Err(e) => {
                tracing::debug!("destinations of the Core: {e}");
                return;
            }
        };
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
