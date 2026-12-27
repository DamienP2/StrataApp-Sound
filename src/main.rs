//! Strata Sound : le cartouchier des régies (jingles, beds, bruitages). Des pages de cartouches,
//! chacune un son de la bibliothèque lancé d'un clic ou d'une touche ; le mixage de chaque régie
//! est écrit dans un flux MXL que le Core envoie vers sa sortie (ST 2110-30, AES67, SDI…). Un
//! plugin derrière le Core (docs/APPLIS.md du Core) : il écoute sur `STRATA_APP_BIND`, le Core le
//! relaie et dit qui est connecté. Les automates (Companion, Stream Deck…) passent par l'API
//! d'automatisation (`control`, une clé) ou par OSC.
mod api;
mod bundle;
mod bus;
mod control;
mod core;
mod dests;
mod files;
mod hands;
mod history;
mod journal;
mod library;
mod mixer;
mod osc;
mod pace;
mod pages;
mod rights;
mod rt;
mod strata;
mod user;

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, RwLock,
    },
};
use strata_mxl::Mxl;
use user::User;

pub type ApiResult<T> = Result<T, (StatusCode, String)>;

/// Du travail bloquant (ffmpeg, appels au Core) hors des fils d'axum.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// Une régie : son nom et les sorties qui sont à elle.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Room {
    pub name: String,
    pub items: Vec<String>,
}

/// La régie de Sound quand le Core n'en règle aucune.
pub const DEFAULT_ROOM: &str = "Régie";

/// Le port OSC par défaut.
pub const OSC_PORT: u16 = 9106;

/// Les réglages de Sound (`settings.json`), réglés dans le Core.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Les sorties par régie.
    pub rooms: Vec<Room>,
    /// La clé de l'API d'automatisation (`Authorization: Bearer <clé>`).
    pub api_key: String,
    /// OSC (UDP) : ouvert ou non, son port.
    pub osc: bool,
    pub osc_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            rooms: Vec::new(),
            api_key: String::new(),
            osc: false,
            osc_port: OSC_PORT,
        }
    }
}

impl Settings {
    fn file(dir: &Path) -> PathBuf {
        dir.join("settings.json")
    }

    pub fn load(dir: &Path) -> Settings {
        let mut s: Settings = std::fs::read_to_string(Self::file(dir))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let key = s.api_key.clone();
        s.clamp();
        if s.api_key != key {
            // Une clé neuve : gardée.
            if let Err(e) = s.save(dir) {
                tracing::warn!("settings: {e}");
            }
        }
        s
    }

    pub(crate) fn clamp(&mut self) {
        for r in &mut self.rooms {
            r.name = r.name.trim().to_string();
        }
        self.rooms.retain(|r| !r.name.is_empty());
        let mut seen = Vec::new();
        self.rooms.retain(|r| {
            let new = !seen.contains(&r.name);
            seen.push(r.name.clone());
            new
        });
        self.api_key = self.api_key.trim().to_string();
        if self.api_key.len() < 16 {
            self.api_key = control::new_key();
        }
        if self.osc_port < 1024 {
            self.osc_port = OSC_PORT;
        }
    }

    pub(crate) fn save(&self, dir: &Path) -> std::io::Result<()> {
        let tmp = Self::file(dir).with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).unwrap_or_default())?;
        std::fs::rename(tmp, Self::file(dir))
    }
}

pub struct App {
    pub app_id: String,
    pub data_dir: PathBuf,
    pub core: core::Core,
    pub lib: library::Library,
    pub pages: pages::Pages,
    settings: RwLock<Settings>,
    buses: Mutex<Vec<Arc<bus::Bus>>>,
    /// Ce qui se règle de chaque régie (`buses.json`).
    confs: Mutex<BTreeMap<String, bus::Conf>>,
    pub dests: dests::Dests,
    pub journal: journal::Journal,
    /// Le poste qui commande chaque régie.
    pub hands: hands::Hands,
    /// Change à chaque changement des pages ou de la bibliothèque (les écrans les relisent).
    version: AtomicU64,
    mxl: Mutex<Option<Arc<Mxl>>>,
    /// Le domaine MXL déjà essayé sans succès.
    failed: Mutex<Option<String>>,
}

impl App {
    /// MXL, ouvert au premier besoin sur le domaine que donne le Core (`STRATA_MXL_DOMAIN`).
    pub fn mxl(&self) -> Option<Arc<Mxl>> {
        let mut m = self.mxl.lock().unwrap();
        if m.is_none() {
            let domain = std::env::var("STRATA_MXL_DOMAIN")
                .ok()
                .filter(|d| !d.is_empty())
                .or_else(|| {
                    self.core.shared().ok().and_then(|v| {
                        v["mxl"]["domain"]
                            .as_str()
                            .or(v["mxl"].as_str())
                            .map(str::to_string)
                    })
                })?;
            if self.failed.lock().unwrap().as_deref() == Some(domain.as_str()) {
                return None;
            }
            match Mxl::open_at(Path::new(&domain)) {
                Ok(x) => {
                    tracing::info!("MXL {} on {domain}", x.version);
                    *m = Some(Arc::new(x));
                }
                Err(e) => {
                    tracing::warn!("MXL: {e}");
                    *self.failed.lock().unwrap() = Some(domain);
                }
            }
        }
        m.clone()
    }

    /// MXL s'il est déjà ouvert (sans rien demander au Core : le fil d'une régie n'attend pas).
    pub fn mxl_now(&self) -> Option<Arc<Mxl>> {
        self.mxl.lock().unwrap().clone()
    }

    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap().clone()
    }

    pub fn set_settings(self: &Arc<Self>, mut v: Settings) -> std::io::Result<Settings> {
        v.clamp();
        v.save(&self.data_dir)?;
        *self.settings.write().unwrap() = v.clone();
        self.sync_buses();
        Ok(v)
    }

    /// Les régies : celles du Core, sinon une seule.
    pub fn rooms(&self) -> Vec<String> {
        let l: Vec<String> = self.settings().rooms.into_iter().map(|r| r.name).collect();
        if l.is_empty() {
            vec![DEFAULT_ROOM.to_string()]
        } else {
            l
        }
    }

    /// Une sortie de chaque régie : ses régies et ses sorties suivent celles du Core.
    pub fn sync_buses(self: &Arc<Self>) {
        let rooms = self.rooms();
        let mut buses = self.buses.lock().unwrap();
        buses.retain(|b| {
            let keep = rooms.contains(&b.room);
            if !keep {
                b.send(bus::Cmd::Quit);
            }
            keep
        });
        for r in &rooms {
            if buses.iter().any(|b| &b.room == r) {
                continue;
            }
            let base = format!("{}/{}", self.app_id, bus::slug(r));
            let mut flow = base.clone();
            let mut k = 2;
            while buses.iter().any(|b| b.flow == flow) {
                flow = format!("{base}-{k}");
                k += 1;
            }
            buses.push(Arc::new(bus::Bus::start(self, r, &flow, self.conf(r))));
        }
        buses.sort_by_key(|b| rooms.iter().position(|r| *r == b.room));
        drop(buses);
        self.dests.poke();
    }

    pub fn buses(&self) -> Vec<Arc<bus::Bus>> {
        self.buses.lock().unwrap().clone()
    }

    pub fn bus(&self, room: &str) -> Option<Arc<bus::Bus>> {
        self.buses
            .lock()
            .unwrap()
            .iter()
            .find(|b| b.room == room)
            .cloned()
    }

    pub fn conf(&self, room: &str) -> bus::Conf {
        self.confs
            .lock()
            .unwrap()
            .get(room)
            .cloned()
            .unwrap_or_default()
    }

    /// Change ce qui se règle d'une régie (gardé, son mixage prévenu, les sorties revues).
    pub fn set_conf(&self, room: &str, c: bus::Conf) -> Result<(), String> {
        let b = self.bus(room).ok_or("no such control room")?;
        {
            let mut l = self.confs.lock().unwrap();
            l.insert(room.to_string(), c.clone());
            let file = self.data_dir.join("buses.json");
            let tmp = file.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(&*l).unwrap_or_default())
                .and_then(|_| std::fs::rename(&tmp, &file))
                .map_err(|e| e.to_string())?;
        }
        b.send(bus::Cmd::Conf(c));
        self.dests.poke();
        Ok(())
    }

    /// Chaque régie et sa sortie d'avant les canaux du Core (vide : aucune).
    pub fn room_outputs(&self) -> Vec<(String, String)> {
        let confs = self.confs.lock().unwrap().clone();
        self.rooms()
            .into_iter()
            .map(|r| {
                let o = confs.get(&r).map(|c| c.output.clone()).unwrap_or_default();
                (r, o)
            })
            .collect()
    }

    /// Le flux de chaque régie.
    pub fn flows(&self) -> std::collections::HashMap<String, String> {
        self.buses()
            .iter()
            .map(|b| (b.room.clone(), b.flow.clone()))
            .collect()
    }

    /// Les pages ou la bibliothèque ont changé.
    pub fn touch(&self) {
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    /// Change les groupes ; le mixage de chaque régie suit.
    pub fn set_groups(&self, l: Vec<mixer::Group>) -> Result<Vec<mixer::Group>, String> {
        let l = self.pages.set_groups(l)?;
        for b in self.buses() {
            b.send(bus::Cmd::Groups(l.clone()));
        }
        self.touch();
        Ok(l)
    }

    /// Une page se montre-t-elle et se lance-t-elle sur cette régie ? (La sienne, ou toutes ; une
    /// régie qui n'existe plus : toutes.)
    pub fn page_in(&self, p: &pages::Page, room: &str) -> bool {
        self.page_room(p).is_none_or(|r| r == room)
    }

    /// La régie à qui est une page.
    pub fn page_room(&self, p: &pages::Page) -> Option<String> {
        self.rooms().into_iter().find(|r| *r == p.room)
    }

    /// Une cartouche prête à partir, lancée par `who`.
    pub fn spec(&self, page: &str, slot: usize, who: mixer::Who) -> Result<mixer::Spec, String> {
        let p = self.pages.get(page).ok_or("no such page")?;
        if slot >= p.slots() {
            return Err("no such cart".into());
        }
        let c = p.cart(slot).ok_or("no such cart")?.clone();
        let s = self.lib.get(&c.sound).ok_or("this cart has no sound")?;
        let pcm = self.lib.pcm(&c.sound)?;
        let n = mixer::Pcm::frames(&*pcm);
        let start = mixer::frames(c.start_ms).min(n);
        let end = c.end_ms.map(mixer::frames).unwrap_or(n).clamp(start, n);
        Ok(mixer::Spec {
            page: p.id.clone(),
            slot,
            cart: c.id.clone(),
            group: c.group.clone(),
            sound: c.sound.clone(),
            name: if c.name.is_empty() { s.name } else { c.name },
            color: c.color.clone(),
            pcm,
            start,
            end,
            fade_in: mixer::frames(c.fade_in_ms).min(end - start),
            fade_out: mixer::frames(c.fade_out_ms).min(end - start),
            gain: mixer::gain(c.level_db),
            looping: c.end == mixer::End::Loop,
            chain: !c.then.is_empty(),
            click: c.click,
            who,
        })
    }

    /// La cartouche lancée à la fin d'une autre (enchaînement), par qui a lancé la première.
    pub fn spec_after(&self, prev: &mixer::Spec) -> Option<mixer::Spec> {
        let (page, slot) = self.pages.chain(&prev.page, prev.slot)?;
        let who = mixer::Who {
            by: "chain".into(),
            ..prev.who.clone()
        };
        self.spec(&page, slot, who).ok()
    }

    /// Ce que dit le journal de qui lance depuis l'interface : son poste, son nom.
    pub fn who(&self, u: &User) -> mixer::Who {
        mixer::Who {
            station: u
                .station
                .as_ref()
                .filter(|st| !st.any)
                .map(|st| st.name.clone())
                .unwrap_or_default(),
            user: if u.display.is_empty() {
                u.name.clone()
            } else {
                u.display.clone()
            },
            by: "ui".into(),
        }
    }

    /// Ce que l'utilisateur peut faire : un administrateur tout, sinon les droits donnés par le
    /// Core.
    pub fn can(&self, u: &User, right: &str) -> bool {
        u.admin
            || u.rights
                .as_ref()
                .is_some_and(|r| r.iter().any(|x| x == right))
    }

    /// Peut-il préparer cette régie (None : l'une au moins) : ce droit, depuis un poste qui la prépare.
    pub fn edits(&self, u: &User, right: &str, room: Option<&str>) -> bool {
        self.can(u, right) && u.station.as_ref().is_none_or(|st| st.prepares(room))
    }

    /// Son poste a-t-il l'antenne de cette régie ?
    pub fn at(&self, u: &User, room: &str) -> bool {
        u.station
            .as_ref()
            .is_some_and(|st| Self::has_room(st, room))
    }

    /// Ce poste a-t-il accès à l'antenne de cette régie (Core › Postes ; avec un Core d'avant, y est-il).
    fn has_room(st: &user::Station, room: &str) -> bool {
        match &st.outputs {
            Some(l) => user::Station::covers(l, room),
            None => st.in_any(&[room.to_string()]),
        }
    }
}

#[derive(rust_embed::RustEmbed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct Web;

/// L'interface : les fichiers construits (`web/dist`), `index.html` pour toute autre adresse.
async fn web(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let (file, path) = match Web::get(path) {
        Some(f) if !path.is_empty() => (f, path.to_string()),
        _ => match Web::get("index.html") {
            Some(f) => (f, "index.html".to_string()),
            None => {
                return (
                    StatusCode::NOT_FOUND,
                    "the interface is not built (web/dist)",
                )
                    .into_response()
            }
        },
    };
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, mime.as_ref().to_string()),
            (header::CACHE_CONTROL, cache.to_string()),
        ],
        file.data,
    )
        .into_response()
}

/// Qui est connecté, ce qu'il peut faire, le serveur.
async fn me(State(s): State<Arc<App>>, headers: HeaderMap, me: User) -> Json<Value> {
    let rooms: Vec<Value> = s
        .rooms()
        .into_iter()
        .map(|r| {
            json!({ "name": r, "mine": s.at(&me, &r),
                "prep": me.station.as_ref().is_none_or(|st| st.prepares(Some(&r))) })
        })
        .collect();
    let s2 = s.clone();
    let tz = blocking(move || {
        s2.core
            .shared()
            .ok()
            .and_then(|v| v["clock"]["timezone"].as_str().map(str::to_string))
    })
    .await
    .ok()
    .flatten();
    Json(json!({
        "user": me,
        "rights": rights::ALL.iter().filter(|r| s.can(&me, r)).collect::<Vec<_>>(),
        // Son poste prépare une régie au moins : les pages de toutes, les groupes, la bibliothèque.
        "prep": me.station.as_ref().is_none_or(|st| st.prepares(None)),
        "hand": hands::Hand::of(&me).map(|h| h.id),
        "rooms": rooms,
        "version": env!("CARGO_PKG_VERSION"),
        "server": std::env::var("STRATA_SERVER_NAME").unwrap_or_default(),
        "timezone": tz,
        "now": library::now_ms(),
        "cockpit": headers.get("x-strata-cockpit").and_then(|v| v.to_str().ok()),
    }))
}

/// Le cockpit demande si quelqu'un voit Sound : tous ceux que le Core laisse passer.
async fn access() -> Json<Value> {
    Json(json!({ "access": true }))
}

/// Le dossier des sons : celui que donne le Core, sinon `<données>/sounds`.
fn sounds_dir(core: &core::Core, data: &Path) -> PathBuf {
    if let Some(d) = std::env::var_os("STRATA_STORAGE_SOUNDS").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    core.runtime()
        .ok()
        .and_then(|v| v["storage"]["sounds"]["dir"].as_str().map(PathBuf::from))
        .unwrap_or_else(|| data.join("sounds"))
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(false)
        .init();
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("strata-sound {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let bind = std::env::var("STRATA_APP_BIND").unwrap_or_else(|_| "127.0.0.1:8106".into());
    let data_dir =
        PathBuf::from(std::env::var("STRATA_APP_DATA").unwrap_or_else(|_| "data".into()));
    let core_url =
        std::env::var("STRATA_CORE_URL").unwrap_or_else(|_| "http://127.0.0.1:8080".into());
    let app_id = std::env::var("STRATA_APP_ID").unwrap_or_else(|_| "sound".into());
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        tracing::error!("ERROR cannot create {}: {e}", data_dir.display());
    }
    let core = core::Core::new(&core_url);
    let lib = library::Library::open(sounds_dir(&core, &data_dir), &data_dir);
    let confs = std::fs::read_to_string(data_dir.join("buses.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let app = Arc::new(App {
        app_id,
        pages: pages::Pages::open(&data_dir),
        data_dir: data_dir.clone(),
        core,
        lib,
        settings: RwLock::new(Settings::load(&data_dir)),
        buses: Mutex::new(Vec::new()),
        confs: Mutex::new(confs),
        dests: dests::Dests::default(),
        journal: journal::Journal::open(&data_dir),
        hands: hands::Hands::default(),
        version: AtomicU64::new(1),
        mxl: Mutex::new(None),
        failed: Mutex::new(None),
    });
    app.sync_buses();
    tracing::info!(
        "Strata Sound {} on {bind}, Core {core_url}, sounds in {}",
        env!("CARGO_PKG_VERSION"),
        app.lib.dir.display()
    );
    {
        let a = app.clone();
        std::thread::spawn(move || dests::Dests::run(a));
        let a = app.clone();
        std::thread::spawn(move || osc::run(a));
        // Le niveau des sons importés avant qu'il soit mesuré, l'un après l'autre.
        let a = app.clone();
        std::thread::spawn(move || {
            while a.lib.measure_one() {
                a.touch();
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        });
        // MXL ouvert ici : le Core peut tarder à répondre, et le fil d'une régie n'attend pas.
        let a = app.clone();
        std::thread::spawn(move || loop {
            a.mxl();
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }
    let router = Router::new()
        .route("/strata/access", get(access))
        .route("/api/me", get(me))
        .merge(strata::routes())
        .merge(api::routes())
        .merge(files::routes())
        .merge(control::routes())
        .fallback(web)
        .with_state(app.clone());
    let listener = match tokio::net::TcpListener::bind(&bind).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!("ERROR cannot listen on {bind}: {e}");
            std::process::exit(1);
        }
    };
    let shutdown = async {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("SIGTERM");
        tokio::select! {
            _ = term.recv() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    };
    let _ = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown)
        .await;
    let a = app.clone();
    let _ = tokio::task::spawn_blocking(move || a.dests.give_back_all(&a)).await;
    tracing::info!("Strata Sound stopped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    /// Sound sans le Core, avec une régie et une page : « Virgule » (50 ms) en case 1, enchaînée
    /// sur « Bed » (case 2).
    fn app(name: &str) -> (Arc<App>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("sound-{name}-{}", pages::new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = Arc::new(App {
            app_id: "sound".into(),
            data_dir: dir.clone(),
            core: core::Core::new("http://127.0.0.1:9"),
            lib: library::Library::open(dir.join("sounds"), &dir),
            pages: pages::Pages::open(&dir),
            settings: RwLock::new(Settings::load(&dir)),
            buses: Mutex::new(Vec::new()),
            confs: Mutex::new(BTreeMap::new()),
            dests: dests::Dests::default(),
            journal: journal::Journal::open(&dir),
            hands: hands::Hands::default(),
            version: AtomicU64::new(1),
            mxl: Mutex::new(None),
            failed: Mutex::new(None),
        });
        app.sync_buses();
        app.lib.add_pcm("s1", "Virgule", &[0.1; 2 * 2400]).unwrap();
        app.lib.add_pcm("s2", "Bed", &[0.1; 2 * 480_000]).unwrap();
        app.pages
            .edit("page-1", |p| {
                let a = pages::Cart {
                    sound: "s1".into(),
                    key: "F1".into(),
                    then: "next".into(),
                    ..pages::Cart::default()
                };
                p.put(a, || "c1".into())?;
                let b = pages::Cart {
                    slot: 1,
                    sound: "s2".into(),
                    ..pages::Cart::default()
                };
                p.put(b, || "c2".into())
            })
            .unwrap();
        (app, dir)
    }

    fn router(app: &Arc<App>) -> Router {
        Router::new()
            .merge(api::routes())
            .merge(control::routes())
            .with_state(app.clone())
    }

    const ROOM: &str = "R%C3%A9gie";
    /// Tout préparer.
    const EDIT: &str = "sound.carts,sound.pages,sound.pages.delete,sound.lock,sound.groups,sound.lib.import,sound.lib.rename,sound.lib.delete";

    /// Une requête relayée par le Core : un utilisateur, ses droits, son poste (dans `rooms`).
    fn req(how: &str, rights: &str, rooms: Option<&str>, body: &str) -> Request<Body> {
        let (method, uri) = how.split_once(' ').unwrap();
        let mut r = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .header("x-strata-user-id", "u1")
            .header("x-strata-user-name", "Ann")
            .header("x-strata-rights", rights);
        if let Some(rooms) = rooms {
            r = r
                .header("x-strata-station", "st1")
                .header("x-strata-station-name", "Son%201")
                .header("x-strata-station-rooms", rooms);
        }
        r.body(Body::from(body.to_string())).unwrap()
    }

    async fn status(app: &Arc<App>, r: Request<Body>) -> u16 {
        router(app).oneshot(r).await.unwrap().status().as_u16()
    }

    /// Attend que la régie en vienne là (2 s au plus).
    fn wait(app: &App, what: impl Fn(&bus::Status) -> bool) -> bool {
        for _ in 0..200 {
            if what(&app.buses()[0].status()) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        false
    }

    /// Une cartouche de la régie qui joue.
    fn on(cart: &str) -> impl Fn(&bus::Status) -> bool + '_ {
        move |s| s.decks.iter().any(|d| d.cart == cart)
    }

    #[tokio::test]
    async fn a_page_leaves_and_comes_back() {
        let (app, dir) = app("bundle");
        let tone: Vec<f32> = (0..96_000).map(|i| (i as f32 / 9.0).sin() * 0.5).collect();
        app.lib.add_pcm("s3", "Tone", &tone).unwrap();
        let g = app.set_groups(vec![mixer::Group {
            name: "Beds".into(),
            single: true,
            duck_db: -12.0,
            ..mixer::Group::default()
        }]);
        let g = g.unwrap()[0].id.clone();
        app.pages
            .edit("page-1", |p| {
                p.carts[1].group = g;
                p.carts[1].then = "c1".into();
                p.put(
                    pages::Cart {
                        slot: 5,
                        sound: "s3".into(),
                        key: "A".into(),
                        start_ms: 120,
                        ..pages::Cart::default()
                    },
                    || "c3".into(),
                )?;
                p.locked = true;
                Ok(())
            })
            .unwrap();
        let get = |u: &str| req(&format!("GET {u}"), EDIT, None, "");
        let r = router(&app)
            .oneshot(get("/api/ui/pages/page-1/export"))
            .await
            .unwrap();
        let said: usize = r.headers()["content-length"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        let file = axum::body::to_bytes(r.into_body(), 1 << 30).await.unwrap();
        assert_eq!(file.len(), said);
        let send = |app: &Arc<App>, b: Vec<u8>, q: &str| {
            let mut r = req(&format!("POST /api/ui/pages/import{q}"), EDIT, None, "");
            *r.body_mut() = Body::from(b);
            router(app).oneshot(r)
        };
        let page = |b: &[u8]| serde_json::from_slice::<pages::Page>(b).unwrap();
        // Ici : les sons y sont déjà, le groupe aussi.
        let r = send(&app, file.to_vec(), "").await.unwrap();
        let p = page(&axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap());
        assert_eq!((app.lib.list().len(), app.pages.groups().len()), (3, 1));
        assert!(p.id != "page-1" && !p.locked && p.carts.len() == 3);
        assert_eq!(p.carts[0].sound, "s1");
        assert_eq!(p.carts[1].then, p.carts[0].id);
        assert!(p.carts[0].id != "c1");
        // Sur un autre serveur : tout arrive.
        let (other, dir2) = self::app("bundle2");
        for s in ["s1", "s2"] {
            other.lib.delete(s).unwrap();
        }
        let r = send(&other, file.to_vec(), "?name=Soir").await.unwrap();
        let p = page(&axum::body::to_bytes(r.into_body(), 1 << 20).await.unwrap());
        assert_eq!((p.name.as_str(), p.id.as_str()), ("Soir", "soir"));
        assert_eq!(other.pages.groups()[0].name, "Beds");
        assert_eq!(p.carts[1].group, other.pages.groups()[0].id);
        assert_eq!((p.carts[2].start_ms, p.carts[2].key.as_str()), (120, "A"));
        let s = other.lib.get(&p.carts[2].sound).unwrap();
        assert_eq!((s.name.as_str(), s.dur_ms), ("Tone", 1000));
        let bytes = |a: &App, id: &str| std::fs::read(a.lib.path(&a.lib.get(id).unwrap())).unwrap();
        assert!(bytes(&other, &s.id) == bytes(&app, "s3"));
        // Coupé, abîmé ou autre chose : refusé, rien ne reste.
        let before = other.pages.list().len();
        let mut bad = file.to_vec();
        let n = bad.len();
        bad.truncate(n - 200_000);
        for b in [bad, b"hello".to_vec(), Vec::new(), vec![0; 4096]] {
            assert_eq!(send(&other, b, "").await.unwrap().status().as_u16(), 400);
        }
        assert_eq!(other.pages.list().len(), before);
        assert_eq!(std::fs::read_dir(&other.lib.dir).unwrap().count(), 3);
        // Sans le droit : ni l'un ni l'autre.
        let r = req("GET /api/ui/pages/page-1/export", "sound.play", None, "");
        assert_eq!(status(&app, r).await, 403);
        let r = req("POST /api/ui/pages/import", "sound.play", None, "");
        assert_eq!(status(&app, r).await, 403);
        // La loupe.
        let d = app.lib.detail("s3", 0, 1000).unwrap();
        assert!(d.len() == 480 && d.iter().all(|v| (120..=128).contains(v)));
        assert!(app.lib.detail("s3", 500, 501).unwrap().len() == 48);
        assert!(app.lib.detail("s3", 1000, 2000).is_err());
        std::fs::remove_dir_all(dir).ok();
        std::fs::remove_dir_all(dir2).ok();
    }

    #[tokio::test]
    async fn a_page_of_one_room_and_undo() {
        let (app, dir) = app("rooms");
        let room = |n: &str| serde_json::from_value(json!({ "id": n, "name": n })).unwrap();
        app.settings.write().unwrap().rooms = vec![room("A"), room("B")];
        app.sync_buses();
        let both = Some("A,B");
        let put = |b: &str| req("PUT /api/ui/pages/page-1", EDIT, None, b);
        assert_eq!(status(&app, put(r#"{"room":"C"}"#)).await, 404);
        assert_eq!(status(&app, put(r#"{"room":"B"}"#)).await, 200);
        // Elle ne se lance que sur la sienne ; sans régie dite, l'API choisit la bonne.
        let body = r#"{"page":"page-1","slot":1}"#;
        let a = req("POST /api/rooms/A/play", "sound.play", both, body);
        assert_eq!(status(&app, a).await, 403);
        let b = req("POST /api/rooms/B/play", "sound.play", both, body);
        assert_eq!(status(&app, b).await, 204);
        assert!(control::room_for(&app, "A", "page-1").is_err());
        assert_eq!(control::room_for(&app, "", "page-1").unwrap().room, "B");
        assert_eq!(app.pages.steps("u1/"), (1, 0));
        // Annulé par celui qui l'a fait, pas par un autre poste.
        let undo = |st| req("POST /api/ui/undo", EDIT, st, "");
        assert_eq!(status(&app, undo(both)).await, 400);
        assert_eq!(status(&app, undo(None)).await, 200);
        assert_eq!(app.pages.get("page-1").unwrap().room, "");
        assert_eq!(control::room_for(&app, "A", "page-1").unwrap().room, "A");
        // La régie disparue : la page est à toutes.
        assert_eq!(status(&app, put(r#"{"room":"B"}"#)).await, 200);
        app.settings.write().unwrap().rooms = vec![room("A")];
        app.sync_buses();
        assert!(control::room_for(&app, "A", "page-1").is_ok());
        std::fs::remove_dir_all(dir).ok();
    }

    #[tokio::test]
    async fn the_antenna_from_a_workstation_only() {
        let (app, dir) = app("air");
        let play_uri = format!("POST /api/rooms/{ROOM}/play");
        let body = r#"{"page":"page-1","slot":1}"#;
        let play = |rights: &str, rooms: Option<&str>| req(&play_uri, rights, rooms, body);
        // Hors poste : préparation, rien ne part (même avec le droit).
        assert_eq!(status(&app, play("sound.play", None)).await, 403);
        let all = format!("POST /api/rooms/{ROOM}/all");
        let r = req(&all, "sound.play", None, r#"{"cmd":"stop"}"#);
        assert_eq!(status(&app, r).await, 403);
        let master = format!("PUT /api/rooms/{ROOM}");
        let r = req(&master, "sound.play", None, r#"{"masterDb":-6}"#);
        assert_eq!(status(&app, r).await, 403);
        // Un poste d'une autre régie, ou sans le droit.
        let other = Some("R%C3%A9gie%20B");
        assert_eq!(status(&app, play("sound.play", other)).await, 403);
        assert_eq!(status(&app, play(EDIT, Some(ROOM))).await, 403);
        assert!(app.buses()[0].status().decks.is_empty());
        // Depuis un poste de la régie, avec le droit : à l'antenne.
        assert_eq!(status(&app, play("sound.play", Some(ROOM))).await, 204);
        assert!(wait(&app, on("c2")));
        // Préparer reste permis hors poste : LOOP / STOP (la lecture suit).
        let end = "PUT /api/ui/pages/page-1/carts/1/end";
        let r = req(end, EDIT, None, r#"{"end":"loop"}"#);
        assert_eq!(status(&app, r).await, 204);
        let c = app.pages.get("page-1").unwrap().cart(1).unwrap().clone();
        assert_eq!(c.end, mixer::End::Loop);
        assert!(wait(&app, |s| s.decks.iter().all(|d| d.looping)));
        // Un Core qui dit les canaux du poste : eux seuls comptent, plus la régie où il est.
        let on = |outputs: &'static str| {
            let mut r = play("sound.play", Some("R%C3%A9gie%20B"));
            r.headers_mut()
                .insert("x-strata-station-outputs", outputs.parse().unwrap());
            r
        };
        assert_eq!(status(&app, on("R%C3%A9gie%20B")).await, 403);
        assert_eq!(status(&app, on("")).await, 403);
        assert_eq!(status(&app, on("R%C3%A9gie%20B,R%C3%A9gie")).await, 204);
        assert_eq!(status(&app, on("*")).await, 204);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_automation_api() {
        let (app, dir) = app("api");
        let key = app.settings().api_key;
        let post = |uri: &str| {
            Request::post(uri)
                .header("authorization", format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap()
        };
        // Sans clé, ou une mauvaise : refusé.
        let r = Request::post("/api/carts/page-1/1/play");
        assert_eq!(status(&app, r.body(Body::empty()).unwrap()).await, 401);
        let r = Request::post("/api/stop-all?key=0123456789abcdef0123");
        assert_eq!(status(&app, r.body(Body::empty()).unwrap()).await, 401);
        assert_eq!(status(&app, post("/api/carts/page-1/9/play")).await, 404);
        assert_eq!(status(&app, post("/api/carts/page-1/1/rewind")).await, 400);
        // Lancée par sa touche, sans poste : « Virgule » joue, puis « Bed » enchaîné.
        assert_eq!(status(&app, post("/api/carts/page-1/F1/play")).await, 200);
        assert!(wait(&app, on("c2")));
        let j = app.journal.list(0, u64::MAX, 10);
        assert_eq!(j.len(), 1);
        assert_eq!((j[0].name.as_str(), j[0].by.as_str()), ("Virgule", "api"));
        assert_eq!(j[0].dur_ms, 50);
        // Pause, reprise, LOOP, fondu.
        assert_eq!(status(&app, post("/api/carts/page-1/2/pause")).await, 200);
        assert!(wait(&app, |s| s.decks.iter().any(|d| d.paused)));
        assert_eq!(status(&app, post("/api/carts/1/2/pause")).await, 200);
        assert!(wait(&app, |s| s.decks.iter().all(|d| !d.paused)));
        let r = post("/api/carts/page-1/2/end?mode=loop");
        assert_eq!(status(&app, r).await, 200);
        assert!(wait(&app, |s| s.decks.iter().all(|d| d.looping)));
        let r = post("/api/carts/page-1/2/fade?ms=50");
        assert_eq!(status(&app, r).await, 200);
        assert!(wait(&app, |s| s.decks.is_empty()));
        let j = app.journal.list(0, u64::MAX, 10);
        assert_eq!(j.len(), 2);
        assert_eq!((j[0].name.as_str(), j[0].by.as_str()), ("Bed", "chain"));
        // Prête, la page montrée, l'état.
        assert_eq!(status(&app, post("/api/carts/page-1/1/cue")).await, 200);
        assert!(wait(&app, |s| s.cued.contains(&("page-1".into(), 0))));
        assert_eq!(status(&app, post("/api/pages/Page%201/select")).await, 200);
        let page = app.buses()[0].status().page;
        assert_eq!(page, Some(("page-1".to_string(), 1)));
        let r = Request::get(format!("/api/state?key={key}"));
        let res = router(&app)
            .oneshot(r.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let body = axum::body::to_bytes(res.into_body(), 1 << 20).await;
        let v: Value = serde_json::from_slice(&body.unwrap()).unwrap();
        assert_eq!(v["rooms"][0]["id"], "regie");
        assert_eq!(v["pages"][0]["carts"][1]["end"], "loop");
        assert_eq!(v["pages"][0]["carts"][0]["then"], "next");
        // OSC : les mêmes commandes.
        osc::run_message(&app, "/rooms/regie/carts/page-1/2/play", &[]).unwrap();
        assert!(wait(&app, |s| s.decks.len() == 1));
        osc::run_message(&app, "/stop-all", &[osc::Arg::Int(0)]).unwrap();
        osc::run_message(&app, "/stop-all", &[osc::Arg::Int(1)]).unwrap();
        assert!(wait(&app, |s| s.decks.is_empty()));
        assert!(osc::run_message(&app, "/carts/page-1/2/end", &[]).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_lock_keeps_the_carts() {
        let (app, dir) = app("lock");
        let lock = "PUT /api/ui/pages/page-1/lock";
        let r = req(lock, "sound.play", Some(ROOM), r#"{"locked":true}"#);
        assert_eq!(status(&app, r).await, 403);
        let r = req(lock, "sound.lock", None, r#"{"locked":true}"#);
        assert_eq!(status(&app, r).await, 204);
        let del = "DELETE /api/ui/pages/page-1/carts/0";
        assert_eq!(status(&app, req(del, EDIT, None, "")).await, 409);
        let swap = "POST /api/ui/pages/page-1/swap";
        let r = req(swap, EDIT, None, r#"{"a":0,"b":1}"#);
        assert_eq!(status(&app, r).await, 409);
        let page = "DELETE /api/ui/pages/page-1";
        assert_eq!(status(&app, req(page, EDIT, None, "")).await, 409);
        assert_eq!(app.pages.get("page-1").unwrap().carts.len(), 2);
        // Un son qui y sert reste dans la bibliothèque.
        let sound = "DELETE /api/sounds/s1";
        assert_eq!(status(&app, req(sound, EDIT, None, "")).await, 409);
        assert!(app.lib.get("s1").is_some());
        // Le lancement reste possible.
        let play = format!("POST /api/rooms/{ROOM}/play");
        let body = r#"{"page":"page-1","slot":1}"#;
        let r = req(&play, "sound.play", Some(ROOM), body);
        assert_eq!(status(&app, r).await, 204);
        let r = req(lock, EDIT, None, r#"{"locked":false}"#);
        assert_eq!(status(&app, r).await, 204);
        assert_eq!(status(&app, req(del, EDIT, None, "")).await, 204);
        // Déverrouillée, le son se supprime.
        assert_eq!(status(&app, req(sound, EDIT, None, "")).await, 204);
        // Une page neuve : un identifiant lisible.
        let body = r#"{"name":"Journal 20h"}"#;
        let r = req("POST /api/ui/pages", EDIT, None, body);
        assert_eq!(status(&app, r).await, 200);
        assert!(app.pages.get("journal-20h").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn each_gesture_has_its_right() {
        let (app, dir) = app("rights");
        let page = "/api/ui/pages/page-1";
        let room = format!("/api/rooms/{ROOM}");
        // Le geste, son droit, son corps ; la réponse avec le droit importe peu, tant qu'il passe.
        let all = [
            (
                format!("POST {room}/play"),
                rights::PLAY,
                r#"{"page":"page-1","slot":1}"#,
            ),
            (
                format!("POST {room}/decks/9"),
                rights::PLAY,
                r#"{"cmd":"stop"}"#,
            ),
            (
                format!("PUT {page}/carts/1/end"),
                rights::PLAY,
                r#"{"end":"loop"}"#,
            ),
            (
                format!("PUT {page}/carts/1/end"),
                rights::CARTS,
                r#"{"end":"loop"}"#,
            ),
            (
                format!("POST {room}/all"),
                rights::STOPALL,
                r#"{"cmd":"stop"}"#,
            ),
            (format!("PUT {room}"), rights::LEVEL, r#"{"masterDb":-6}"#),
            (
                format!("PUT {page}/carts/1"),
                rights::CARTS,
                r#"{"sound":"s2"}"#,
            ),
            (format!("POST {page}/carts/1/copy"), rights::CARTS, ""),
            (
                format!("POST {page}/carts/1/move"),
                rights::CARTS,
                r#"{"page":"page-1"}"#,
            ),
            (
                format!("POST {page}/swap"),
                rights::CARTS,
                r#"{"a":0,"b":1}"#,
            ),
            (format!("DELETE {page}/carts/0"), rights::CARTS, ""),
            (
                "POST /api/ui/pages".into(),
                rights::PAGES,
                r#"{"name":"Soir"}"#,
            ),
            (format!("PUT {page}"), rights::PAGES, r#"{"name":"Nuit"}"#),
            (format!("POST {page}/copy"), rights::PAGES, ""),
            (format!("GET {page}/export"), rights::PAGES, ""),
            ("POST /api/ui/pages/import".into(), rights::PAGES, ""),
            (
                format!("PUT {page}/lock"),
                rights::LOCK,
                r#"{"locked":false}"#,
            ),
            ("DELETE /api/ui/pages/soir".into(), rights::PAGES_DELETE, ""),
            ("PUT /api/ui/groups".into(), rights::GROUPS, "[]"),
            ("POST /api/sounds".into(), rights::LIB_IMPORT, ""),
            (
                "GET /api/ui/files/x?dir=../x".into(),
                rights::LIB_IMPORT,
                "",
            ),
            (
                "POST /api/ui/files/x/import".into(),
                rights::LIB_IMPORT,
                r#"{"name":"a.txt"}"#,
            ),
            (
                "PUT /api/sounds/s1".into(),
                rights::LIB_RENAME,
                r#"{"name":"Jingle"}"#,
            ),
            ("DELETE /api/sounds/s1".into(), rights::LIB_DELETE, ""),
            ("GET /api/journal".into(), rights::JOURNAL, ""),
        ];
        let web = || {
            Router::new()
                .merge(api::routes())
                .merge(files::routes())
                .with_state(app.clone())
        };
        let mut seen = std::collections::BTreeSet::new();
        for (how, right, body) in &all {
            seen.insert(*right);
            // Tous les autres droits ne suffisent pas (LOOP / STOP : à l'antenne ou en préparant).
            let others: Vec<&str> = rights::ALL
                .into_iter()
                .filter(|r| {
                    r != right
                        && !(how.ends_with("/end") && [rights::PLAY, rights::CARTS].contains(r))
                })
                .collect();
            let no = web()
                .oneshot(req(how, &others.join(","), Some(ROOM), body))
                .await
                .unwrap();
            assert_eq!(no.status().as_u16(), 403, "{how} without {right}");
            let yes = web()
                .oneshot(req(how, right, Some(ROOM), body))
                .await
                .unwrap();
            assert!(
                ![401, 403, 405].contains(&yes.status().as_u16()),
                "{how} with {right}"
            );
        }
        assert_eq!(seen.len(), rights::ALL.len());
        // Prendre la main : un des droits d'antenne.
        let hand = format!("POST {room}/hand");
        assert_eq!(status(&app, req(&hand, EDIT, Some(ROOM), "")).await, 403);
        assert_eq!(
            status(&app, req(&hand, rights::LEVEL, Some(ROOM), "")).await,
            204
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
