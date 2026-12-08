//! Strata Sound : le cartouchier des régies (jingles, beds, bruitages). Des pages de cartouches,
//! chacune un son de la bibliothèque lancé d'un clic ou d'une touche ; le mixage de chaque régie
//! est écrit dans un flux MXL que le Core envoie vers sa sortie (ST 2110-30, AES67, SDI…). Un
//! plugin derrière le Core (docs/APPLIS.md du Core) : il écoute sur `STRATA_APP_BIND`, le Core le
//! relaie et dit qui est connecté.
mod api;
mod bus;
mod core;
mod dests;
mod library;
mod mixer;
mod pages;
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

/// Les réglages de Sound (`settings.json`), réglés dans le Core.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Les sorties par régie.
    pub rooms: Vec<Room>,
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
        s.clamp();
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
            if !c.output.is_empty() && l.iter().any(|(r, x)| r != room && x.output == c.output) {
                return Err("this output is used by another control room".into());
            }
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

    /// La sortie de chaque régie qui en a une, et son flux.
    pub fn outputs(&self) -> Vec<(String, String)> {
        let confs = self.confs.lock().unwrap().clone();
        self.buses()
            .iter()
            .filter_map(|b| {
                let o = confs.get(&b.room)?.output.clone();
                (!o.is_empty()).then(|| (o, b.flow.clone()))
            })
            .collect()
    }

    /// Les pages ou la bibliothèque ont changé.
    pub fn touch(&self) {
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    /// Une cartouche prête à partir.
    pub fn spec(&self, page: &str, slot: usize) -> Result<mixer::Spec, String> {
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
            sound: c.sound.clone(),
            name: if c.name.is_empty() { s.name } else { c.name },
            color: c.color.clone(),
            pcm,
            start,
            end,
            fade_in: mixer::frames(c.fade_in_ms).min(end - start),
            fade_out: mixer::frames(c.fade_out_ms).min(end - start),
            gain: mixer::gain(c.level_db),
            then: c.end,
        })
    }

    /// La cartouche qui suit une cartouche « Suivante » : la prochaine de sa page.
    pub fn spec_after(&self, page: &str, slot: usize) -> Option<mixer::Spec> {
        let p = self.pages.get(page)?;
        let next = p.after(slot)?.slot;
        self.spec(page, next).ok()
    }

    /// Ce que l'utilisateur peut faire : un administrateur tout, sinon les droits donnés par le
    /// Core.
    pub fn can(&self, u: &User, right: &str) -> bool {
        u.admin
            || u.rights
                .as_ref()
                .is_some_and(|r| r.iter().any(|x| x == right))
    }

    /// Peut-il lancer des cartouches sur cette régie : le droit, depuis un de ses postes.
    pub fn on_air(&self, u: &User, room: &str) -> bool {
        self.can(u, "sound.play")
            && u.station
                .as_ref()
                .is_some_and(|st| st.in_any(&[room.to_string()]))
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
            let mine = me
                .station
                .as_ref()
                .is_some_and(|st| st.in_any(std::slice::from_ref(&r)));
            json!({ "name": r, "air": s.on_air(&me, &r), "mine": mine })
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
        "rights": { "play": s.can(&me, "sound.play"), "edit": s.can(&me, "sound.edit") },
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
        // MXL ouvert dès qu'une régie a une sortie (ici : le Core peut tarder à répondre).
        let a = app.clone();
        std::thread::spawn(move || loop {
            if !a.outputs().is_empty() {
                a.mxl();
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }
    let router = Router::new()
        .route("/strata/access", get(access))
        .route("/api/me", get(me))
        .merge(strata::routes())
        .merge(api::routes())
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
