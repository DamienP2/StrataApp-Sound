//! Le mixage d'une régie : les cartouches lancées, chacune une voix (son gain, ses fondus, sa
//! fin, sa pause), sommées en stéréo 48 kHz par blocs de 10 ms, puis le master. Les mesures du master : les
//! crêtes de chaque canal, la sonie à court terme (LUFS, BS.1770, 3 s) et la crête vraie (dBTP,
//! suréchantillonnage ×4).
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, sync::Arc};

use crate::library::now_ms;

/// La fréquence du son de Strata.
pub const RATE: u64 = 48_000;
/// Stéréo.
pub const CH: usize = 2;
/// Un bloc : 10 ms.
pub const BLOCK: usize = 480;
/// Un arrêt sans fondu : 10 ms, sans clic.
const DECLICK: u64 = 480;
/// Un fondu demandé sur une cartouche sans fondu de sortie : 2 s.
pub const FADE_MS: u64 = 2000;

/// Des échantillons stéréo entrelacés, lus où l'on veut.
pub trait Pcm: Send + Sync {
    /// Lit à partir de l'image `at` ; rend le nombre d'images lues.
    fn read(&self, at: u64, out: &mut [f32]) -> usize;
    /// Le nombre d'images.
    fn frames(&self) -> u64;
}

/// Ce qui se passe à la fin d'une cartouche : elle s'arrête (STOP) ou repart du début (LOOP).
/// `next` : l'ancienne « Suivante », relue comme STOP enchaînée sur la suivante de la page.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum End {
    #[default]
    Stop,
    Loop,
    Next,
}

/// Ce que fait un clic sur une cartouche qui joue.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Click {
    /// Elle s'arrête (avec son fondu de sortie).
    #[default]
    Stop,
    /// Elle repart du début.
    Restart,
    /// Elle se met en pause (un autre clic la reprend).
    Pause,
}

/// Qui a lancé une cartouche (le journal) : le poste et la personne, et par où (`ui`, `api`,
/// `osc`, `chain` : à la fin d'une autre).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Who {
    pub station: String,
    pub user: String,
    pub by: String,
}

/// Plusieurs cartouches à la fois, ou une seule (la nouvelle arrête les autres).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Overlay,
    Single,
}

/// Un groupe de cartouches.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Group {
    pub id: String,
    pub name: String,
    /// Une à la fois : une cartouche lancée arrête celles du groupe.
    pub single: bool,
    /// Le ducking : combien de dB en moins pendant qu'une autre joue (0 : aucun).
    pub duck_db: f32,
}

/// Le temps que met le ducking à baisser, à remonter (images).
const DUCK_DOWN: f32 = 0.2 * RATE as f32;
const DUCK_UP: f32 = 0.8 * RATE as f32;

/// Une cartouche à lancer.
#[derive(Clone)]
pub struct Spec {
    pub page: String,
    pub slot: usize,
    pub cart: String,
    /// Son groupe (vide : aucun).
    pub group: String,
    pub sound: String,
    pub name: String,
    pub color: String,
    pub pcm: Arc<dyn Pcm>,
    /// Début et fin, en images du fichier.
    pub start: u64,
    pub end: u64,
    pub fade_in: u64,
    pub fade_out: u64,
    /// Le gain de la cartouche (linéaire).
    pub gain: f32,
    pub looping: bool,
    /// Une autre cartouche part à sa fin.
    pub chain: bool,
    pub click: Click,
    pub who: Who,
}

/// Une voix qui joue.
struct Voice {
    id: u64,
    spec: Spec,
    pos: u64,
    /// L'heure de son départ (ms depuis 1970) et ce qu'elle a joué (images).
    started: u64,
    played: u64,
    /// En pause, et son gain de pause (qui va vers 0 ou 1 en 10 ms, sans clic).
    paused: bool,
    pg: f32,
    /// Déjà repartie du début (boucle) : plus de fondu d'entrée.
    looped: bool,
    looping: bool,
    /// Le fader de la voix (linéaire) : voulu, et où il en est.
    fader: f32,
    fader_now: f32,
    /// Le ducking (dB, 0 : aucun), et le gain où il en est.
    duck: f32,
    duck_now: f32,
    /// Un fondu de sortie en cours : ce qui reste, sur combien.
    fade: Option<(u64, u64)>,
    /// Un fondu demandé (pas un simple arrêt).
    fading: bool,
    done: bool,
}

/// Une voix telle que la montre l'interface.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Deck {
    pub id: u64,
    pub page: String,
    pub slot: usize,
    pub cart: String,
    pub sound: String,
    pub name: String,
    pub color: String,
    /// Depuis le début de la cartouche (ou de ce tour de boucle).
    pub pos_ms: u64,
    pub dur_ms: u64,
    /// Début de la cartouche dans le fichier, et sa longueur entière.
    pub start_ms: u64,
    pub file_ms: u64,
    #[serde(rename = "loop")]
    pub looping: bool,
    pub fading: bool,
    pub paused: bool,
    pub fader_db: f32,
    /// Baissée par le ducking (dB).
    pub duck_db: f32,
    /// Une autre cartouche part à sa fin.
    pub chain: bool,
}

/// Une cartouche qui a fini de jouer (le journal).
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub page: String,
    pub slot: usize,
    pub cart: String,
    pub name: String,
    /// Son départ (ms depuis 1970) et ce qu'elle a joué (ms, pauses non comprises).
    pub started: u64,
    pub played_ms: u64,
    pub who: Who,
}

/// dB → linéaire (−∞ sous −90 dB).
pub fn gain(db: f32) -> f32 {
    if db <= -90.0 {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

/// linéaire → dB.
pub fn db(g: f32) -> f32 {
    if g <= 0.0 {
        -120.0
    } else {
        20.0 * g.log10()
    }
}

/// ms → images.
pub fn frames(ms: u64) -> u64 {
    ms * RATE / 1000
}

fn ms(frames: u64) -> u64 {
    frames * 1000 / RATE
}

impl Voice {
    fn new(id: u64, spec: Spec) -> Voice {
        let looping = spec.looping;
        Voice {
            id,
            pos: spec.start,
            spec,
            started: now_ms(),
            played: 0,
            paused: false,
            pg: 1.0,
            looped: false,
            looping,
            fader: 1.0,
            fader_now: 1.0,
            duck: 0.0,
            duck_now: 1.0,
            fade: None,
            fading: false,
            done: false,
        }
    }

    /// En pause, ou reprise (sans clic).
    fn pause(&mut self, on: bool) {
        self.paused = on;
    }

    /// Arrêtée au plus vite, sans clic.
    fn stop(&mut self) {
        let left = self.fade.map_or(DECLICK, |(l, _)| l.min(DECLICK));
        self.fade = Some((left, DECLICK));
        self.fading = false;
    }

    /// Arrêtée avec son fondu de sortie (sans : sans clic).
    fn stop_soft(&mut self) {
        if self.spec.fade_out > 0 {
            self.fade_out(self.spec.fade_out);
        } else {
            self.stop();
        }
    }

    /// Un fondu de sortie, de `len` images au plus.
    fn fade_out(&mut self, len: u64) {
        let len = len.max(1);
        // Déjà en fondu : il ne repart pas plus haut.
        let left = match self.fade {
            Some((l, t)) => (l as f64 / t as f64 * len as f64) as u64,
            None => len,
        };
        self.fade = Some((left.max(1), len));
        self.fading = true;
    }

    /// Ajoute la voix à `out` à partir de l'image `from` du bloc. Rend l'image du bloc où elle a
    /// fini d'elle-même (sa fin, sans boucle).
    fn render(&mut self, out: &mut [f32], from: usize, scratch: &mut Vec<f32>) -> Option<usize> {
        let n = out.len() / CH;
        let duck = gain(self.duck);
        let (g0, g1) = (self.fader_now * self.duck_now, self.fader * duck);
        (self.fader_now, self.duck_now) = (self.fader, duck);
        // En pause, silencieuse : elle attend (arrêtée pendant sa pause, elle part).
        if self.paused && self.pg <= 0.0 {
            self.done = self.fade.is_some();
            return None;
        }
        let span = (n - from).max(1) as f32;
        let step = 1.0 / DECLICK as f32;
        let mut i = from;
        while !self.done {
            if self.pos >= self.spec.end {
                if self.looping && self.spec.end > self.spec.start {
                    self.pos = self.spec.start;
                    self.looped = true;
                } else {
                    self.done = true;
                    return Some(i);
                }
            }
            if i >= n {
                break;
            }
            let seg = ((n - i) as u64).min(self.spec.end - self.pos) as usize;
            scratch.clear();
            scratch.resize(seg * CH, 0.0);
            self.spec.pcm.read(self.pos, scratch);
            for k in 0..seg {
                let p = self.pos + k as u64;
                if self.paused {
                    self.pg = (self.pg - step).max(0.0);
                } else if self.pg < 1.0 {
                    self.pg = (self.pg + step).min(1.0);
                }
                let mut env = self.spec.gain * self.pg;
                if !self.looped && self.spec.fade_in > 0 {
                    let d = p - self.spec.start;
                    if d < self.spec.fade_in {
                        env *= d as f32 / self.spec.fade_in as f32;
                    }
                }
                if !self.looping && self.spec.fade_out > 0 {
                    let left = self.spec.end - p;
                    if left < self.spec.fade_out {
                        env *= left as f32 / self.spec.fade_out as f32;
                    }
                }
                if let Some((left, total)) = self.fade.as_mut() {
                    env *= *left as f32 / *total as f32;
                    *left = left.saturating_sub(1);
                    if *left == 0 {
                        self.done = true;
                    }
                }
                let g = g0 + (g1 - g0) * ((i + k - from + 1) as f32 / span);
                let o = (i + k) * CH;
                for c in 0..CH {
                    out[o + c] += scratch[k * CH + c] * env * g;
                }
                if self.done || (self.paused && self.pg <= 0.0) {
                    self.pos = p + 1;
                    self.played += k as u64 + 1;
                    self.done |= self.fade.is_some() && self.paused;
                    return None;
                }
            }
            self.pos += seg as u64;
            self.played += seg as u64;
            i += seg;
        }
        None
    }

    fn deck(&self) -> Deck {
        let s = &self.spec;
        Deck {
            id: self.id,
            page: s.page.clone(),
            slot: s.slot,
            cart: s.cart.clone(),
            sound: s.sound.clone(),
            name: s.name.clone(),
            color: s.color.clone(),
            pos_ms: ms(self.pos.saturating_sub(s.start)),
            dur_ms: ms(s.end.saturating_sub(s.start)),
            start_ms: ms(s.start),
            file_ms: ms(s.pcm.frames()),
            looping: self.looping,
            fading: self.fading,
            paused: self.paused,
            fader_db: (db(self.fader) * 10.0).round() / 10.0,
            duck_db: (self.duck * 10.0).round() / 10.0,
            chain: s.chain,
        }
    }

    fn played(&self) -> Played {
        let s = &self.spec;
        Played {
            page: s.page.clone(),
            slot: s.slot,
            cart: s.cart.clone(),
            name: s.name.clone(),
            started: self.started,
            played_ms: ms(self.played),
            who: s.who.clone(),
        }
    }
}

/// Le mixage : les voix, le master.
pub struct Mix {
    voices: Vec<Voice>,
    next_id: u64,
    pub mode: Mode,
    pub groups: Vec<Group>,
    /// Le master (linéaire) : voulu, et où il en est.
    pub master: f32,
    master_now: f32,
    scratch: Vec<f32>,
    /// Les cartouches qui ont fini de jouer, pas encore notées au journal.
    ended: Vec<Played>,
}

impl Default for Mix {
    fn default() -> Self {
        Mix {
            voices: Vec::new(),
            next_id: 1,
            mode: Mode::Overlay,
            groups: Vec::new(),
            master: 1.0,
            master_now: 1.0,
            scratch: Vec::new(),
            ended: Vec::new(),
        }
    }
}

impl Mix {
    pub fn with(groups: Vec<Group>) -> Mix {
        Mix {
            groups,
            ..Mix::default()
        }
    }

    /// Lance une cartouche (une seule à la fois, dans la régie ou dans son groupe : les autres
    /// s'arrêtent avec leur fondu).
    pub fn play(&mut self, spec: Spec) -> u64 {
        let all = self.mode == Mode::Single;
        let group = self.group(&spec.group).is_some_and(|g| g.single);
        for v in self.voices.iter_mut().filter(|v| v.fade.is_none()) {
            if all || (group && v.spec.group == spec.group) {
                v.stop_soft();
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        let mut v = Voice::new(id, spec);
        // Lancée sous une autre : déjà baissée.
        v.duck = self.duck_of(&v).0;
        v.duck_now = gain(v.duck);
        self.voices.push(v);
        id
    }

    fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| !id.is_empty() && g.id == id)
    }

    /// Le ducking voulu d'une voix (dB), et celui de son groupe. Une cartouche la baisse si elle
    /// joue hors du groupe, sans être en train de s'arrêter ; pas celle d'un autre groupe qui se
    /// baisse lui-même (deux tapis ne se baissent pas l'un l'autre).
    fn duck_of(&self, v: &Voice) -> (f32, f32) {
        let depth = self.group(&v.spec.group).map_or(0.0, |g| g.duck_db);
        let under = depth < 0.0
            && self.voices.iter().any(|o| {
                o.id != v.id
                    && o.fade.is_none()
                    && !o.done
                    && !o.paused
                    && o.spec.group != v.spec.group
                    && self.group(&o.spec.group).is_none_or(|g| g.duck_db >= 0.0)
            });
        (if under { depth } else { 0.0 }, depth)
    }

    /// Le ducking de chaque voix avance d'un bloc de `n` images.
    fn duck(&mut self, n: usize) {
        let want: Vec<(f32, f32)> = self.voices.iter().map(|v| self.duck_of(v)).collect();
        for (v, (to, depth)) in self.voices.iter_mut().zip(want) {
            let step = depth.min(-6.0).abs() * n as f32;
            v.duck = if to < v.duck {
                (v.duck - step / DUCK_DOWN).max(to)
            } else {
                (v.duck + step / DUCK_UP).min(to)
            };
        }
    }

    /// Les voix d'une cartouche qui jouent encore (pas en train de s'arrêter).
    fn live<'a>(&'a mut self, cart: &'a str) -> impl Iterator<Item = &'a mut Voice> + 'a {
        self.voices
            .iter_mut()
            .filter(move |v| v.spec.cart == cart && v.fade.is_none())
    }

    /// Un clic sur la cartouche : lancée si elle ne joue pas, reprise si elle est en pause ;
    /// sinon ce que dit son réglage (arrêtée, relancée, en pause).
    pub fn toggle(&mut self, spec: Spec) -> Option<u64> {
        let click = spec.click;
        let mut on = false;
        let mut resumed = false;
        for v in self.live(&spec.cart) {
            on = true;
            if v.paused {
                v.pause(false);
                resumed = true;
            }
        }
        if !on {
            return Some(self.play(spec));
        }
        if resumed {
            return None;
        }
        match click {
            Click::Stop => self.stop_cart(&spec.cart),
            Click::Pause => self.live(&spec.cart).for_each(|v| v.pause(true)),
            Click::Restart => {
                self.live(&spec.cart).for_each(Voice::stop);
                return Some(self.play(spec));
            }
        }
        None
    }

    /// Lancée (ou reprise si elle est en pause) ; rien si elle joue déjà.
    pub fn start(&mut self, spec: Spec) -> Option<u64> {
        let mut on = false;
        for v in self.live(&spec.cart) {
            on = true;
            v.pause(false);
        }
        (!on).then(|| self.play(spec))
    }

    /// Une cartouche arrêtée avec son fondu de sortie.
    pub fn stop_cart(&mut self, cart: &str) {
        self.live(cart).for_each(Voice::stop_soft);
    }

    /// Une cartouche en pause, ou reprise.
    pub fn pause_cart(&mut self, cart: &str) {
        let on = !self.live(cart).any(|v| v.paused);
        self.live(cart).for_each(|v| v.pause(on));
    }

    /// Une cartouche fondue (en `ms`, sinon son fondu de sortie, sinon 2 s).
    pub fn fade_cart(&mut self, cart: &str, ms: Option<u64>) {
        let ids: Vec<u64> = self.live(cart).map(|v| v.id).collect();
        for id in ids {
            self.fade_by(id, ms);
        }
    }

    /// La boucle des voix d'une cartouche (LOOP, STOP pendant qu'elle joue).
    pub fn loop_cart(&mut self, cart: &str, on: bool) {
        self.live(cart).for_each(|v| v.looping = on);
    }

    fn voice(&mut self, id: u64) -> Option<&mut Voice> {
        self.voices.iter_mut().find(|v| v.id == id)
    }

    pub fn stop(&mut self, id: u64) {
        if let Some(v) = self.voice(id) {
            v.stop();
        }
    }

    pub fn pause(&mut self, id: u64, on: bool) {
        if let Some(v) = self.voice(id) {
            v.pause(on);
        }
    }

    /// Un fondu de sortie : celui de la cartouche, sinon 2 s.
    pub fn fade(&mut self, id: u64) {
        self.fade_by(id, None);
    }

    /// Un fondu de sortie de `ms` (None : celui de la cartouche, sinon 2 s).
    pub fn fade_by(&mut self, id: u64, ms: Option<u64>) {
        if let Some(v) = self.voice(id) {
            let len = match ms {
                Some(ms) => frames(ms.min(60_000)),
                None if v.spec.fade_out > 0 => v.spec.fade_out,
                None => frames(FADE_MS),
            };
            if len == 0 {
                v.stop();
            } else {
                v.fade_out(len);
            }
        }
    }

    pub fn set_loop(&mut self, id: u64, on: bool) {
        if let Some(v) = self.voice(id) {
            v.looping = on;
        }
    }

    pub fn set_fader(&mut self, id: u64, db: f32) {
        if let Some(v) = self.voice(id) {
            v.fader = gain(db.clamp(-90.0, 6.0));
        }
    }

    pub fn stop_all(&mut self) {
        for v in &mut self.voices {
            v.stop();
        }
    }

    pub fn fade_all(&mut self, ms: Option<u64>) {
        let ids: Vec<u64> = self.voices.iter().map(|v| v.id).collect();
        for id in ids {
            self.fade_by(id, ms);
        }
    }

    /// Un bloc (`out` : stéréo entrelacé, remis à zéro), pas encore limité (`Limiter`). `next` donne la cartouche qui suit une
    /// cartouche enchaînée finie : elle part à l'image près, dans le même bloc.
    pub fn render(&mut self, out: &mut [f32], next: &mut dyn FnMut(&Spec) -> Option<Spec>) {
        out.fill(0.0);
        self.duck(out.len() / CH);
        let mut k = 0;
        let mut from: Vec<usize> = vec![0; self.voices.len()];
        while k < self.voices.len() {
            let ended = self.voices[k].render(out, from[k], &mut self.scratch);
            if let Some(at) = ended {
                if self.voices[k].spec.chain && !self.voices[k].fading {
                    if let Some(s) = next(&self.voices[k].spec) {
                        self.play(s);
                        from.push(at);
                    }
                }
            }
            k += 1;
        }
        for v in self.voices.iter().filter(|v| v.done) {
            self.ended.push(v.played());
        }
        self.voices.retain(|v| !v.done);
        let n = out.len() / CH;
        let (m0, m1) = (self.master_now, self.master);
        self.master_now = m1;
        for i in 0..n {
            let g = m0 + (m1 - m0) * ((i + 1) as f32 / n as f32);
            for c in 0..CH {
                let x = &mut out[i * CH + c];
                *x *= g;
            }
        }
    }

    pub fn decks(&self) -> Vec<Deck> {
        self.voices.iter().map(Voice::deck).collect()
    }

    /// Les cartouches qui ont fini de jouer depuis le dernier appel.
    pub fn take_ended(&mut self) -> Vec<Played> {
        std::mem::take(&mut self.ended)
    }

    /// Les cartouches enchaînées qui iront jusqu'à leur fin : (page, case).
    pub fn cued(&self) -> Vec<(String, usize)> {
        self.voices
            .iter()
            .filter(|v| v.spec.chain && !v.looping && v.fade.is_none())
            .map(|v| (v.spec.page.clone(), v.spec.slot))
            .collect()
    }
}

/// Un filtre du second ordre (forme directe I).
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 2]) -> Biquad {
        Biquad {
            b,
            a,
            ..Biquad::default()
        }
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// Le filtre de pondération K de BS.1770 à 48 kHz : l'étage de tête, puis le passe-haut RLB.
fn k_filter() -> [Biquad; 2] {
    [
        Biquad::new(
            [1.53512485958697, -2.69169618940638, 1.19839281085285],
            [-1.69065929318241, 0.73248077421585],
        ),
        Biquad::new([1.0, -2.0, 1.0], [-1.99004745483398, 0.99007225036621]),
    ]
}

/// Le suréchantillonnage ×4 de la crête vraie (BS.1770, annexe 2) : quatre phases de 12 coefficients.
const TP: [[f64; 12]; 4] = [
    [
        0.0017089843750,
        0.0109863281250,
        -0.0196533203125,
        0.0332031250000,
        -0.0594482421875,
        0.1373291015625,
        0.9721679687500,
        -0.1022949218750,
        0.0476074218750,
        -0.0266113281250,
        0.0148925781250,
        -0.0083007812500,
    ],
    [
        -0.0291748046875,
        0.0292968750000,
        -0.0517578125000,
        0.0891113281250,
        -0.1665039062500,
        0.4650878906250,
        0.7797851562500,
        -0.2003173828125,
        0.1015625000000,
        -0.0582275390625,
        0.0330810546875,
        -0.0189208984375,
    ],
    [
        -0.0189208984375,
        0.0330810546875,
        -0.0582275390625,
        0.1015625000000,
        -0.2003173828125,
        0.7797851562500,
        0.4650878906250,
        -0.1665039062500,
        0.0891113281250,
        -0.0517578125000,
        0.0292968750000,
        -0.0291748046875,
    ],
    [
        -0.0083007812500,
        0.0148925781250,
        -0.0266113281250,
        0.0476074218750,
        -0.1022949218750,
        0.9721679687500,
        0.1373291015625,
        -0.0594482421875,
        0.0332031250000,
        -0.0196533203125,
        0.0109863281250,
        0.0017089843750,
    ],
];

/// Les mesures du master.
pub struct Meter {
    /// La crête de chaque canal (linéaire), qui retombe de 20 dB/s.
    level: [f32; CH],
    /// La crête tenue 2 s : sa valeur, les images qui restent.
    hold: [(f32, u64); CH],
    k: [[Biquad; 2]; CH],
    /// Les 12 derniers échantillons de chaque canal (crête vraie).
    hist: [[f64; 12]; CH],
    /// Les carrés moyens et la crête vraie par tranche de 100 ms (les 3 dernières secondes).
    slices: VecDeque<(f64, f32)>,
    acc: f64,
    acc_tp: f32,
    acc_n: u64,
}

impl Default for Meter {
    fn default() -> Self {
        Meter {
            level: [0.0; CH],
            hold: [(0.0, 0); CH],
            k: [k_filter(), k_filter()],
            hist: [[0.0; 12]; CH],
            slices: VecDeque::new(),
            acc: 0.0,
            acc_tp: 0.0,
            acc_n: 0,
        }
    }
}

const SLICE: u64 = RATE / 10;
const HOLD: u64 = 2 * RATE;

impl Meter {
    /// Un bloc du master (stéréo entrelacé).
    pub fn process(&mut self, pcm: &[f32]) {
        let n = (pcm.len() / CH) as u64;
        let fall = 10f32.powf(-20.0 * n as f32 / RATE as f32 / 20.0);
        for c in 0..CH {
            let mut peak = 0f32;
            for i in 0..n as usize {
                peak = peak.max(pcm[i * CH + c].abs());
            }
            self.level[c] = peak.max(self.level[c] * fall);
            let h = &mut self.hold[c];
            if peak >= h.0 || h.1 <= n {
                *h = (peak, HOLD);
            } else {
                h.1 -= n;
            }
        }
        for i in 0..n as usize {
            let mut sq = 0.0;
            for c in 0..CH {
                let x = pcm[i * CH + c];
                let [a, b] = &mut self.k[c];
                let y = b.run(a.run(x as f64));
                sq += y * y;
                let h = &mut self.hist[c];
                h.copy_within(1.., 0);
                h[11] = x as f64;
                self.acc_tp = self.acc_tp.max(true_peak(h));
            }
            self.acc += sq;
            self.acc_n += 1;
            if self.acc_n == SLICE {
                self.slices
                    .push_back((self.acc / SLICE as f64, self.acc_tp));
                if self.slices.len() > 30 {
                    self.slices.pop_front();
                }
                self.acc = 0.0;
                self.acc_tp = 0.0;
                self.acc_n = 0;
            }
        }
    }

    /// La crête de chaque canal (dBFS).
    pub fn peak_db(&self) -> [f32; CH] {
        self.level.map(db)
    }

    /// La crête tenue de chaque canal (dBFS).
    pub fn hold_db(&self) -> [f32; CH] {
        self.hold.map(|h| db(h.0))
    }

    /// La sonie à court terme (LUFS, 3 s) ; None dans le silence.
    pub fn lufs(&self) -> Option<f32> {
        if self.slices.is_empty() {
            return None;
        }
        let ms = self.slices.iter().map(|s| s.0).sum::<f64>() / self.slices.len() as f64;
        let l = -0.691 + 10.0 * ms.log10();
        (l > -70.0).then_some(l as f32)
    }

    /// La crête vraie des 3 dernières secondes (dBTP) ; None dans le silence.
    pub fn true_peak(&self) -> Option<f32> {
        let tp = self.slices.iter().map(|s| s.1).fold(self.acc_tp, f32::max);
        (tp > 1e-4).then(|| db(tp))
    }
}

/// Le plafond de la sortie : −1 dBTP (EBU R 128).
const CEIL: f32 = 0.891_250_9;
/// Le temps que met le gain à descendre (1,8 ms), et le retard du limiteur (2 ms) : il voit une
/// crête venir et baisse avant elle, sans rien couper. Les 10 images de plus sont celles que
/// couvre le filtre de la crête vraie.
const ATTACK: usize = 86;
const LOOK: usize = ATTACK + 10;
/// La remontée du gain, par image (environ 100 ms).
const RELEASE: f64 = 1.0 / 4800.0;

/// Le limiteur de la sortie : plusieurs cartouches ensemble ne saturent pas. Sous le plafond, le
/// son passe tel quel.
pub struct Limiter {
    hist: [[f64; 12]; CH],
    /// Les images en attente.
    late: VecDeque<[f32; CH]>,
    /// Le gain voulu le plus bas des `LOOK + 1` dernières images : (image, gain) croissants.
    low: VecDeque<(u64, f64)>,
    at: u64,
    env: f64,
    /// Les derniers gains, et leur somme : leur moyenne est appliquée.
    gains: VecDeque<f64>,
    sum: f64,
    /// Depuis combien d'images le gain est de 1.
    flat: usize,
}

impl Default for Limiter {
    fn default() -> Self {
        Limiter {
            hist: [[0.0; 12]; CH],
            late: VecDeque::from(vec![[0.0; CH]; LOOK]),
            low: VecDeque::new(),
            at: 0,
            env: 1.0,
            gains: VecDeque::from(vec![1.0; ATTACK]),
            sum: ATTACK as f64,
            flat: ATTACK,
        }
    }
}

impl Limiter {
    pub fn process(&mut self, pcm: &mut [f32]) {
        for x in pcm.iter_mut().filter(|x| !x.is_finite()) {
            *x = 0.0;
        }
        let old = self.hist.iter().flatten().fold(0f64, |m, x| m.max(x.abs()));
        let top = pcm.iter().fold(old as f32, |m, x| m.max(x.abs()));
        // Le filtre ne monte jamais une crête au-delà du double : rien à chercher sous la moitié.
        let quiet = top < CEIL / 2.0;
        for f in pcm.as_chunks_mut::<CH>().0 {
            let mut peak = 0f32;
            for (x, h) in f.iter().zip(self.hist.iter_mut()) {
                h.copy_within(1.., 0);
                h[11] = *x as f64;
                if !quiet {
                    peak = peak.max(x.abs()).max(true_peak(h));
                }
            }
            let want = if peak > CEIL {
                (CEIL / peak) as f64
            } else {
                1.0
            };
            while self.low.back().is_some_and(|l| l.1 >= want) {
                self.low.pop_back();
            }
            self.low.push_back((self.at, want));
            if self.low[0].0 + (LOOK as u64) < self.at {
                self.low.pop_front();
            }
            self.at += 1;
            let min = self.low[0].1;
            self.env = if min <= self.env {
                min
            } else {
                let e = self.env + (min - self.env) * RELEASE;
                if min - e < 1e-4 {
                    min
                } else {
                    e
                }
            };
            self.gains.push_back(self.env);
            self.sum += self.env - self.gains.pop_front().unwrap_or(1.0);
            self.flat = if self.env == 1.0 { self.flat + 1 } else { 0 };
            if self.flat >= ATTACK {
                self.sum = ATTACK as f64;
            }
            let g = (self.sum / ATTACK as f64) as f32;
            self.late.push_back(*f);
            let old = self.late.pop_front().unwrap_or_default();
            *f = old.map(|x| (x * g).clamp(-1.0, 1.0));
        }
    }
}

/// La crête entre les échantillons (×4) autour du milieu des 12 derniers.
fn true_peak(h: &[f64; 12]) -> f32 {
    TP.iter()
        .map(|phase| {
            let v: f64 = phase.iter().zip(h.iter().rev()).map(|(c, x)| c * x).sum();
            v.abs() as f32
        })
        .fold(0.0, f32::max)
}

/// La sonie d'un son entier (LUFS intégrés, BS.1770-4 : blocs de 400 ms tous les 100 ms, portes
/// à −70 LUFS puis 10 LU sous la moyenne).
#[derive(Default)]
pub struct Loudness {
    k: Option<[[Biquad; 2]; CH]>,
    /// L'énergie de chaque tranche de 100 ms.
    slices: Vec<f64>,
    acc: f64,
    n: u64,
}

/// La sonie d'un son muet.
pub const SILENT: f32 = -70.0;

impl Loudness {
    pub fn push(&mut self, pcm: &[f32]) {
        let k = self.k.get_or_insert_with(|| [k_filter(), k_filter()]);
        for f in pcm.as_chunks::<CH>().0 {
            for (x, [a, b]) in f.iter().zip(k.iter_mut()) {
                let y = b.run(a.run(*x as f64));
                self.acc += y * y;
            }
            self.n += 1;
            if self.n == SLICE {
                self.slices.push(self.acc / SLICE as f64);
                (self.acc, self.n) = (0.0, 0);
            }
        }
    }

    /// `SILENT` au plus bas ; un son de moins de 400 ms : sa moyenne.
    pub fn lufs(&self) -> f32 {
        let of = |ms: f64| -0.691 + 10.0 * ms.log10();
        let mean = |l: &[f64]| l.iter().sum::<f64>() / l.len().max(1) as f64;
        let blocks: Vec<f64> = if self.slices.len() < 4 {
            let n = self.slices.len() as u64 * SLICE + self.n;
            let all = self.slices.iter().sum::<f64>() * SLICE as f64 + self.acc;
            vec![all / n.max(1) as f64]
        } else {
            self.slices.windows(4).map(mean).collect()
        };
        let above =
            |min: f64| -> Vec<f64> { blocks.iter().copied().filter(|b| of(*b) > min).collect() };
        let loud = above(SILENT as f64);
        if loud.is_empty() {
            return SILENT;
        }
        let kept = above(of(mean(&loud)) - 10.0);
        (of(mean(&kept)) as f32).max(SILENT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_limiter_never_clips() {
        let tone = |i: usize, f: f64, a: f64| {
            (a * (i as f64 * f * std::f64::consts::TAU / RATE as f64).sin()) as f32
        };
        let run = |f: &dyn Fn(usize) -> f32, n: usize| {
            let mut l = Limiter::default();
            let mut m = Meter::default();
            let mut out = Vec::new();
            for b in 0..n / BLOCK {
                let mut pcm: Vec<f32> = (0..BLOCK).flat_map(|i| [f(b * BLOCK + i); CH]).collect();
                l.process(&mut pcm);
                m.process(&pcm);
                out.extend(pcm);
            }
            (out, m.true_peak().unwrap())
        };
        // Sous le plafond : le même son, 2 ms plus tard.
        let soft = |i: usize| tone(i, 440.0, 0.8);
        let (out, _) = run(&soft, 48_000);
        for i in LOOK..48_000 {
            assert_eq!(out[i * CH], soft(i - LOOK));
        }
        // Trois fois trop fort, d'un coup, au plus défavorable (crête entre deux échantillons).
        for f in [60.0, 1000.0, 11_000.0, 12_000.0] {
            let loud = |i: usize| {
                if i < 9_600 {
                    tone(i, f, 0.1)
                } else {
                    tone(i, f, 3.0) + if f == 12_000.0 { 0.5 } else { 0.0 }
                }
            };
            let (out, tp) = run(&loud, 96_000);
            assert!(tp < -0.9, "{f} Hz: {tp} dBTP");
            let top = out[48_000..].iter().fold(0f32, |m, x| m.max(x.abs()));
            assert!(f > 2000.0 || top > 0.88, "{f} Hz: {top}");
        }
        // Après une crête, le gain revient à 1 : le son repasse tel quel.
        let hit = |i: usize| if i == 5_000 { 2.0 } else { soft(i) };
        let (out, _) = run(&hit, 192_000);
        assert_eq!(out[191_000 * CH], soft(191_000 - LOOK));
        // Une valeur folle d'un fichier ne passe pas.
        let (out, _) = run(&|i| if i == 100 { f32::NAN } else { soft(i) }, 4_800);
        assert!(out.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn the_loudness_of_a_whole_sound() {
        let tone = |secs: f64, db: f64| -> Vec<f32> {
            let a = 10f64.powf(db / 20.0);
            (0..(secs * RATE as f64) as u64)
                .flat_map(|i| {
                    let x = a * (i as f64 * 1000.0 * std::f64::consts::TAU / RATE as f64).sin();
                    [x as f32; CH]
                })
                .collect()
        };
        let of = |parts: &[Vec<f32>]| {
            let mut l = Loudness::default();
            parts.iter().for_each(|p| l.push(p));
            l.lufs()
        };
        // 1 kHz à −23 dBFS sur les deux canaux : −23 LUFS (EBU Tech 3341, cas 1).
        assert!((of(&[tone(5.0, -23.0)]) + 23.0).abs() < 0.1);
        // Le silence et ce qui est 10 LU plus bas ne comptent pas (cas 3).
        let v = of(&[tone(10.0, -36.0), tone(60.0, -23.0), tone(10.0, -36.0)]);
        assert!((v + 23.0).abs() < 0.1, "{v}");
        let v = of(&[tone(2.0, -20.0), vec![0.0; 10 * 96_000]]);
        assert!((v + 20.0).abs() < 0.6, "{v}");
        // Plus court qu'un bloc.
        assert!((of(&[tone(0.2, -20.0)]) + 20.0).abs() < 0.3);
        assert_eq!(of(&[vec![0.0; 96_000]]), SILENT);
        assert_eq!(of(&[]), SILENT);
    }

    /// Un son fait d'une fonction de l'image.
    struct Gen {
        n: u64,
        f: fn(u64) -> f32,
    }

    impl Pcm for Gen {
        fn read(&self, at: u64, out: &mut [f32]) -> usize {
            let k = (out.len() / CH).min(self.n.saturating_sub(at) as usize);
            for i in 0..k {
                let v = (self.f)(at + i as u64);
                out[i * CH] = v;
                out[i * CH + 1] = v;
            }
            k
        }

        fn frames(&self) -> u64 {
            self.n
        }
    }

    fn spec(cart: &str, slot: usize, n: u64, f: fn(u64) -> f32) -> Spec {
        Spec {
            page: "p".into(),
            slot,
            cart: cart.into(),
            group: String::new(),
            sound: "s".into(),
            name: cart.into(),
            color: "b".into(),
            pcm: Arc::new(Gen { n, f }),
            start: 0,
            end: n,
            fade_in: 0,
            fade_out: 0,
            gain: 1.0,
            looping: false,
            chain: false,
            click: Click::Stop,
            who: Who::default(),
        }
    }

    fn block(m: &mut Mix) -> Vec<f32> {
        let mut out = vec![0.0; BLOCK * CH];
        m.render(&mut out, &mut |_| None);
        out
    }

    #[test]
    fn sums_and_ends() {
        let mut m = Mix::default();
        m.play(spec("a", 0, 1000, |_| 0.25));
        m.play(spec("b", 1, 100_000, |_| 0.5));
        let out = block(&mut m);
        assert!((out[0] - 0.75).abs() < 1e-6 && (out[1] - 0.75).abs() < 1e-6);
        assert_eq!(m.decks().len(), 2);
        // « a » finit à 1000 images : il ne reste que « b ».
        block(&mut m);
        let out = block(&mut m);
        assert_eq!(m.decks().len(), 1);
        assert!((out[(BLOCK - 1) * CH] - 0.5).abs() < 1e-6);
        // Le master (le limiteur vient après).
        m.master = gain(-6.0);
        block(&mut m);
        let out = block(&mut m);
        assert!((out[0] - 0.5 * gain(-6.0)).abs() < 1e-4);
        m.master = 4.0;
        block(&mut m);
        assert_eq!(block(&mut m)[0], 2.0);
    }

    #[test]
    fn fades() {
        let mut m = Mix::default();
        let mut s = spec("a", 0, 10 * BLOCK as u64, |_| 1.0);
        s.fade_in = BLOCK as u64;
        s.fade_out = BLOCK as u64;
        m.play(s);
        let out = block(&mut m);
        assert_eq!(out[0], 0.0);
        assert!((out[BLOCK / 2 * CH] - 0.5).abs() < 0.01);
        let out = block(&mut m);
        assert_eq!(out[0], 1.0);
        for _ in 2..9 {
            block(&mut m);
        }
        let out = block(&mut m);
        assert!((out[BLOCK / 2 * CH] - 0.5).abs() < 0.01);
        assert!(m.decks().is_empty());
        // Un fondu demandé : 2 s sans fondu de sortie, puis la voix part.
        let id = m.play(spec("b", 0, 1_000_000, |_| 1.0));
        m.fade(id);
        assert!(m.decks()[0].fading);
        let half = (frames(FADE_MS) as usize / BLOCK) / 2;
        let mut out = Vec::new();
        for _ in 0..half {
            out = block(&mut m);
        }
        assert!((out[(BLOCK - 1) * CH] - 0.5).abs() < 0.01);
        for _ in 0..half {
            block(&mut m);
        }
        assert!(m.decks().is_empty());
    }

    #[test]
    fn loops_and_next() {
        let mut m = Mix::default();
        let mut s = spec("a", 0, 300, |i| i as f32);
        s.looping = true;
        let id = m.play(s);
        let out = block(&mut m);
        assert_eq!(out[300 * CH], 0.0);
        assert_eq!(out[301 * CH], 1.0);
        assert_eq!(m.decks()[0].pos_ms, ms(BLOCK as u64 - 300));
        // La boucle coupée : elle finit au bout de ce tour.
        m.set_loop(id, false);
        block(&mut m);
        assert!(m.decks().is_empty());
        // Enchaînée : la suivante part à l'image près.
        let mut s = spec("a", 3, 100, |_| 0.25);
        s.chain = true;
        m.play(s);
        assert_eq!(m.cued(), vec![("p".to_string(), 3)]);
        let mut out = vec![0.0; BLOCK * CH];
        m.render(&mut out, &mut |prev| {
            (prev.slot == 3).then(|| spec("b", 4, 10_000, |_| 0.5))
        });
        assert_eq!(out[99 * CH], 0.25);
        assert_eq!(out[100 * CH], 0.5);
        assert_eq!(m.decks()[0].slot, 4);
        assert_eq!(m.decks()[0].pos_ms, ms(BLOCK as u64 - 100));
    }

    #[test]
    fn groups_and_ducking() {
        let group = |id: &str, single: bool, duck_db: f32| Group {
            id: id.into(),
            name: id.into(),
            single,
            duck_db,
        };
        let mut m = Mix {
            groups: vec![
                group("bed", true, -12.0),
                group("rain", false, -6.0),
                group("fx", false, 0.0),
            ],
            ..Mix::default()
        };
        let of = |cart: &str, g: &str, n: u64| Spec {
            group: g.into(),
            ..spec(cart, 0, n, |_| 0.5)
        };
        let run = |m: &mut Mix, blocks: usize| (0..blocks).for_each(|_| drop(block(m)));
        let duck = |m: &Mix, cart: &str| {
            let l = m.decks();
            l.iter().find(|d| d.cart == cart).map(|d| d.duck_db)
        };
        m.play(of("bed1", "bed", 9_600_000));
        m.play(of("rain", "rain", 9_600_000));
        run(&mut m, 100);
        // Deux groupes qui se baissent ne se baissent pas l'un l'autre.
        assert_eq!((duck(&m, "bed1"), duck(&m, "rain")), (Some(0.0), Some(0.0)));
        // Un bruitage d'une seconde : ils baissent en 200 ms, sans à-coup.
        m.play(of("hit", "fx", RATE));
        let mut last = 1.5f32;
        for _ in 0..20 {
            let out = block(&mut m);
            for i in 0..BLOCK {
                assert!((out[i * CH] - last).abs() < 0.001, "{} {last}", out[i * CH]);
                last = out[i * CH];
            }
        }
        assert_eq!(duck(&m, "bed1"), Some(-12.0));
        assert_eq!(duck(&m, "rain"), Some(-6.0));
        let want = 0.5 + 0.5 * gain(-12.0) + 0.5 * gain(-6.0);
        assert!((last - want).abs() < 1e-3);
        // Un autre tapis remplace le premier, et part déjà baissé ; la pluie reste.
        m.play(of("bed2", "bed", 9_600_000));
        run(&mut m, 2);
        assert_eq!((duck(&m, "bed1"), duck(&m, "bed2")), (None, Some(-12.0)));
        assert!(duck(&m, "rain").is_some() && duck(&m, "hit").is_some());
        // Le bruitage fini, ils remontent en 800 ms.
        run(&mut m, 79 + 40);
        let up = duck(&m, "bed2").unwrap();
        assert!(up < -5.0 && up > -7.0, "{up}");
        run(&mut m, 42);
        assert_eq!(duck(&m, "bed2"), Some(0.0));
        // Une cartouche sans groupe les baisse aussi ; en pause ou en fondu, non.
        let id = m.play(of("free", "", 9_600_000));
        run(&mut m, 25);
        assert_eq!(duck(&m, "bed2"), Some(-12.0));
        m.pause(id, true);
        run(&mut m, 85);
        assert_eq!(duck(&m, "bed2"), Some(0.0));
        // Le groupe réglé pendant la lecture : suivi.
        m.pause(id, false);
        m.groups[0].duck_db = -18.0;
        run(&mut m, 25);
        assert_eq!(duck(&m, "bed2"), Some(-18.0));
        m.groups.clear();
        run(&mut m, 250);
        assert_eq!(duck(&m, "bed2"), Some(0.0));
    }

    #[test]
    fn single_and_toggle() {
        let mut m = Mix {
            mode: Mode::Single,
            ..Mix::default()
        };
        m.play(spec("a", 0, 1_000_000, |_| 0.5));
        m.play(spec("b", 1, 1_000_000, |_| 0.25));
        // « a » s'arrête sans clic en 10 ms.
        let out = block(&mut m);
        assert!(out[(BLOCK - 1) * CH] < 0.26);
        assert_eq!(m.decks().len(), 1);
        // Relancée, « b » s'arrête.
        assert!(m.toggle(spec("b", 1, 1_000_000, |_| 0.25)).is_none());
        block(&mut m);
        assert!(m.decks().is_empty());
        assert!(m.toggle(spec("b", 1, 1_000_000, |_| 0.25)).is_some());
        let id = m.decks()[0].id;
        m.set_fader(id, -6.0);
        block(&mut m);
        let out = block(&mut m);
        assert!((out[0] - 0.25 * gain(-6.0)).abs() < 1e-4);
        assert_eq!(m.decks()[0].fader_db, -6.0);
        m.stop_all();
        block(&mut m);
        assert!(m.decks().is_empty());
    }

    #[test]
    fn pause_and_clicks() {
        let mut m = Mix::default();
        let mut s = spec("a", 0, 1_000_000, |_| 0.5);
        s.click = Click::Pause;
        assert!(m.toggle(s.clone()).is_some());
        block(&mut m);
        // Un clic : en pause, sans clic (10 ms), puis rien ; la position ne bouge plus.
        assert!(m.toggle(s.clone()).is_none());
        let out = block(&mut m);
        assert!(out[0] > 0.4 && out[(BLOCK - 1) * CH] == 0.0);
        assert!(m.decks()[0].paused);
        let pos = m.decks()[0].pos_ms;
        assert_eq!(block(&mut m)[0], 0.0);
        assert_eq!(m.decks()[0].pos_ms, pos);
        // Un autre : reprise ; « play » ne la relance pas.
        assert!(m.toggle(s.clone()).is_none());
        block(&mut m);
        assert!((block(&mut m)[0] - 0.5).abs() < 1e-6);
        assert!(m.start(s.clone()).is_none());
        assert_eq!(m.decks().len(), 1);
        // Arrêtée pendant sa pause : elle part.
        m.pause_cart("a");
        block(&mut m);
        m.stop_cart("a");
        block(&mut m);
        assert!(m.decks().is_empty());
        let ended = m.take_ended();
        assert_eq!(ended.len(), 1);
        assert_eq!((ended[0].cart.as_str(), ended[0].played_ms), ("a", 50));
        assert!(m.take_ended().is_empty());
        // Relancée : l'ancienne voix s'arrête, une nouvelle part du début.
        s.click = Click::Restart;
        m.play(s.clone());
        block(&mut m);
        assert!(m.toggle(s.clone()).is_some());
        block(&mut m);
        assert_eq!(m.decks().len(), 1);
        assert_eq!(m.decks()[0].pos_ms, 10);
        // Fondue en 100 ms, puis partie.
        m.fade_cart("a", Some(100));
        for _ in 0..10 {
            block(&mut m);
        }
        assert!(m.decks().is_empty());
        // LOOP pendant la lecture.
        m.play(spec("b", 1, 600, |_| 0.5));
        m.loop_cart("b", true);
        for _ in 0..5 {
            block(&mut m);
        }
        assert!(m.decks()[0].looping);
        m.fade_all(Some(0));
        block(&mut m);
        assert!(m.decks().is_empty());
    }

    fn sine(m: &mut Meter, amp: f32, freq: f64, phase: f64, secs: u64) {
        let mut buf = vec![0.0; BLOCK * CH];
        let mut t = 0u64;
        for _ in 0..secs * RATE / BLOCK as u64 {
            for i in 0..BLOCK {
                let v = amp
                    * (2.0 * std::f64::consts::PI * freq * t as f64 / RATE as f64 + phase).sin()
                        as f32;
                buf[i * CH] = v;
                buf[i * CH + 1] = v;
                t += 1;
            }
            m.process(&buf);
        }
    }

    #[test]
    fn loudness_and_true_peak() {
        let mut m = Meter::default();
        assert_eq!(m.lufs(), None);
        // Un sinus de 1 kHz à −20 dBFS sur les deux canaux : −20 LUFS.
        sine(&mut m, gain(-20.0), 1000.0, 0.0, 4);
        let l = m.lufs().unwrap();
        assert!((l + 20.0).abs() < 0.3, "{l}");
        assert!((m.peak_db()[0] + 20.0).abs() < 0.1);
        assert!((m.hold_db()[1] + 20.0).abs() < 0.1);
        // Fs/4 déphasé de 45° : les échantillons à −3 dB, la crête vraie à 0 dBTP.
        let mut m = Meter::default();
        sine(&mut m, 1.0, 12_000.0, std::f64::consts::FRAC_PI_4, 1);
        let tp = m.true_peak().unwrap();
        assert!((m.peak_db()[0] + 3.01).abs() < 0.1);
        assert!(tp > -0.6 && tp < 0.3, "{tp}");
    }
}
