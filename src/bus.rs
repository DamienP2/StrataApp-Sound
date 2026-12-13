//! La sortie d'une régie : son mixage, écrit en continu dans son flux MXL
//! (`sound/<régie>/audio`, stéréo 48 kHz), que le Core envoie vers la sortie choisie. Un fil par
//! régie, qui écrit 20 ms en avance par blocs de 10 ms : une cartouche part dans les 20 ms.
//! Chaque cartouche finie est notée au journal de diffusion.
use serde::{Deserialize, Serialize};
use std::{
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{
    journal::Entry,
    mixer::{self, Deck, Meter, Mix, Mode, Spec, BLOCK, CH, RATE},
    App,
};

/// L'avance de l'écriture sur l'heure de MXL.
const LEAD: u64 = 2 * BLOCK as u64;

/// Ce qui se règle d'une régie, gardé (`buses.json`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Conf {
    /// La destination du Core d'avant les canaux (vide : aucune) : dite au Core, qui la reprend ;
    /// les sorties de la régie se donnent maintenant dans le Core.
    pub output: String,
    pub mode: Mode,
    pub master_db: f32,
}

impl Default for Conf {
    fn default() -> Self {
        Conf {
            output: String::new(),
            mode: Mode::Overlay,
            master_db: 0.0,
        }
    }
}

pub enum Cmd {
    /// Un clic : lancée, ou ce que dit son réglage si elle joue.
    Toggle(Box<Spec>),
    /// Lancée, ou reprise si elle est en pause.
    Play(Box<Spec>),
    /// Prête (PRÊT sur sa case) : (page, case, cartouche).
    Cue(String, usize, String),
    StopCart(String),
    PauseCart(String),
    FadeCart(String, Option<u64>),
    LoopCart(String, bool),
    Stop(u64),
    Fade(u64),
    Pause(u64, bool),
    Loop(u64, bool),
    Fader(u64, f32),
    StopAll,
    FadeAll(Option<u64>),
    Conf(Conf),
    Quit,
}

/// L'état d'une régie, montré à tous.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub room: String,
    pub flow: String,
    pub conf: Conf,
    pub decks: Vec<Deck>,
    /// Les cartouches prêtes (celles qui partiront à la fin d'une autre, celles qu'on a dites
    /// prêtes) : [page, case].
    pub cued: Vec<(String, usize)>,
    /// La page montrée sur cette régie, choisie de dehors (API, OSC), et combien de fois.
    pub page: Option<(String, u64)>,
    pub peak: [f32; CH],
    pub hold: [f32; CH],
    pub lufs: Option<f32>,
    pub tp: Option<f32>,
    /// Le flux MXL est écrit.
    pub mxl: bool,
    pub error: Option<String>,
}

pub struct Bus {
    pub room: String,
    pub flow: String,
    tx: Mutex<mpsc::Sender<Cmd>>,
    pub status: Arc<Mutex<Status>>,
    page: Mutex<Option<(String, u64)>>,
}

/// Le nom d'un flux d'après celui de la régie (« Régie A » → `regie-a`).
pub fn slug(name: &str) -> String {
    let s = crate::pages::slug(name);
    if s.is_empty() {
        "room".into()
    } else {
        s
    }
}

/// Un niveau au dixième de dB (−120 sous −90 dB) : l'état ne change pas pour rien.
fn round(db: f32) -> f32 {
    if db < -90.0 {
        -120.0
    } else {
        (db * 10.0).round() / 10.0
    }
}

impl Bus {
    pub fn start(app: &Arc<App>, room: &str, flow: &str, conf: Conf) -> Bus {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status {
            room: room.to_string(),
            flow: flow.to_string(),
            conf: conf.clone(),
            peak: [-120.0; CH],
            hold: [-120.0; CH],
            ..Status::default()
        }));
        let mut e = Engine {
            app: app.clone(),
            room: room.to_string(),
            flow: flow.to_string(),
            conf,
            mix: Mix::default(),
            meter: Meter::default(),
            status: status.clone(),
            out: None,
            tried: None,
            armed: Vec::new(),
        };
        std::thread::Builder::new()
            .name(format!("bus-{flow}"))
            .spawn(move || e.run(rx))
            .expect("bus thread");
        Bus {
            room: room.to_string(),
            flow: flow.to_string(),
            tx: Mutex::new(tx),
            status,
            page: Mutex::new(None),
        }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.lock().unwrap().send(c);
    }

    pub fn status(&self) -> Status {
        let mut s = self.status.lock().unwrap().clone();
        s.page = self.page.lock().unwrap().clone();
        s
    }

    /// La page à montrer sur les écrans de la régie.
    pub fn select(&self, page: &str) {
        let mut p = self.page.lock().unwrap();
        let n = p.as_ref().map_or(0, |x| x.1) + 1;
        *p = Some((page.to_string(), n));
    }
}

struct Engine {
    app: Arc<App>,
    room: String,
    flow: String,
    conf: Conf,
    mix: Mix,
    meter: Meter,
    status: Arc<Mutex<Status>>,
    out: Option<strata_mxl::AudioWriter>,
    /// Le dernier essai d'ouvrir le flux MXL, sans succès.
    tried: Option<Instant>,
    /// Les cartouches dites prêtes : (page, case, cartouche).
    armed: Vec<(String, usize, String)>,
}

impl Engine {
    fn apply(&mut self, c: Conf) {
        self.mix.mode = c.mode;
        self.mix.master = mixer::gain(c.master_db);
        self.conf = c;
    }

    /// Le flux MXL, ouvert quand le Core a donné une sortie à la régie (fermé sinon).
    fn open(&mut self) -> Option<String> {
        if !self.app.dests.has(&self.room) {
            self.out = None;
            return None;
        }
        if self.out.is_some() {
            return None;
        }
        if self
            .tried
            .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
        {
            return self.status.lock().unwrap().error.clone();
        }
        let Some(mxl) = self.app.mxl_now() else {
            self.tried = Some(Instant::now());
            return Some("MXL is not available".into());
        };
        let id = strata_mxl::flow_id(&format!("{}/audio", self.flow));
        match mxl.audio_writer(id, &format!("Sound · {}", self.room), CH as u32) {
            Ok(w) => {
                tracing::info!("{}/audio written to MXL", self.flow);
                self.out = Some(w);
                self.tried = None;
                None
            }
            Err(e) => {
                tracing::warn!("MXL {}: {e}", self.flow);
                self.tried = Some(Instant::now());
                Some(e)
            }
        }
    }

    fn run(&mut self, rx: mpsc::Receiver<Cmd>) {
        let c = self.conf.clone();
        self.apply(c);
        let t0 = Instant::now();
        let mut written: Option<u64> = None;
        let mut had_out = false;
        let mut buf = vec![0f32; BLOCK * CH];
        let mut shown = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(2)) {
                Ok(Cmd::Quit) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                Ok(c) => self.command(c),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            while let Ok(c) = rx.try_recv() {
                if matches!(c, Cmd::Quit) {
                    return;
                }
                self.command(c);
            }
            let error = self.open();
            if self.out.is_some() != had_out {
                had_out = self.out.is_some();
                written = None;
            }
            let now = match &self.out {
                Some(w) => w.now(),
                None => (t0.elapsed().as_nanos() * RATE as u128 / 1_000_000_000) as u64,
            };
            let mut at = match written {
                Some(w) if w >= now && w <= now + RATE => w,
                _ => now + LEAD,
            };
            while at < now + LEAD {
                let app = self.app.clone();
                self.mix.render(&mut buf, &mut |prev| app.spec_after(prev));
                if let Some(w) = self.out.as_mut() {
                    if let Err(e) = w.write_interleaved(&buf) {
                        tracing::warn!("MXL {}: {e}", self.flow);
                        self.out = None;
                    }
                }
                self.meter.process(&buf);
                at += BLOCK as u64;
            }
            written = Some(at);
            self.journal();
            if shown.elapsed() >= Duration::from_millis(20) {
                shown = Instant::now();
                let mut s = self.status.lock().unwrap();
                s.conf = self.conf.clone();
                s.decks = self.mix.decks();
                s.cued = self
                    .mix
                    .cued()
                    .into_iter()
                    .filter_map(|(p, slot)| self.app.pages.chain(&p, slot))
                    .chain(self.armed.iter().map(|(p, slot, _)| (p.clone(), *slot)))
                    .collect();
                s.peak = self.meter.peak_db().map(round);
                s.hold = self.meter.hold_db().map(round);
                s.lufs = self.meter.lufs();
                s.tp = self.meter.true_peak();
                s.mxl = self.out.is_some();
                s.error = error;
            }
        }
        tracing::info!("{} stopped", self.flow);
    }

    /// Les cartouches finies, notées au journal de diffusion.
    fn journal(&mut self) {
        for p in self.mix.take_ended() {
            let page_name = self
                .app
                .pages
                .get(&p.page)
                .map(|x| x.name)
                .unwrap_or_default();
            self.app.journal.add(Entry {
                at: p.started,
                room: self.room.clone(),
                page: p.page,
                page_name,
                slot: p.slot,
                cart: p.cart,
                name: p.name,
                dur_ms: p.played_ms,
                station: p.who.station,
                user: p.who.user,
                by: p.who.by,
            });
        }
    }

    fn command(&mut self, c: Cmd) {
        match c {
            Cmd::Toggle(s) => {
                self.armed.retain(|a| a.2 != s.cart);
                self.mix.toggle(*s);
            }
            Cmd::Play(s) => {
                self.armed.retain(|a| a.2 != s.cart);
                self.mix.start(*s);
            }
            Cmd::Cue(page, slot, cart) => {
                if !self.armed.iter().any(|a| a.2 == cart) {
                    self.armed.push((page, slot, cart));
                }
            }
            Cmd::StopCart(cart) => {
                self.armed.retain(|a| a.2 != cart);
                self.mix.stop_cart(&cart);
            }
            Cmd::PauseCart(cart) => self.mix.pause_cart(&cart),
            Cmd::FadeCart(cart, ms) => self.mix.fade_cart(&cart, ms),
            Cmd::LoopCart(cart, on) => self.mix.loop_cart(&cart, on),
            Cmd::Stop(id) => self.mix.stop(id),
            Cmd::Fade(id) => self.mix.fade(id),
            Cmd::Pause(id, on) => self.mix.pause(id, on),
            Cmd::Loop(id, on) => self.mix.set_loop(id, on),
            Cmd::Fader(id, db) => self.mix.set_fader(id, db),
            Cmd::StopAll => {
                self.armed.clear();
                self.mix.stop_all();
            }
            Cmd::FadeAll(ms) => self.mix.fade_all(ms),
            Cmd::Conf(c) => self.apply(c),
            Cmd::Quit => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Régie A"), "regie-a");
        assert_eq!(slug("  Studio 2 / Sport "), "studio-2-sport");
        assert_eq!(slug("…"), "room");
    }
}
