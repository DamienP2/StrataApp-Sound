//! L'API de l'interface : les pages et leurs cartouches (`/api/ui/pages`), la bibliothèque, ce
//! que fait chaque régie (lancer, arrêter, fondre, sa lecture, son master), le journal de
//! diffusion, et le WebSocket qui montre tout cela à tous en temps réel. Ce qui part à l'antenne
//! n'est permis qu'avec le droit, depuis un poste de la régie ; ailleurs on prépare.
use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        DefaultBodyLimit, Path as UrlPath, Query, State,
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, put},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::io::AsyncWriteExt;

use crate::hands::Hand;
use crate::{
    blocking,
    bundle::{self, Export},
    bus::{self, Cmd},
    control,
    mixer::{End, Mode},
    pages::{self, Cart, Page, LAYOUTS},
    rights,
    user::User,
    ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/live", get(live))
        .route("/api/journal", get(journal))
        .route("/api/ui/pages", post(new_page))
        .route(
            "/api/ui/pages/import",
            post(import_page).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/ui/pages/{id}", put(edit_page).delete(delete_page))
        .route("/api/ui/pages/{id}/copy", post(copy_page))
        .route("/api/ui/pages/{id}/export", get(export_page))
        .route("/api/ui/pages/{id}/lock", put(lock_page))
        .route(
            "/api/ui/pages/{id}/carts/{slot}",
            put(put_cart).delete(delete_cart),
        )
        .route("/api/ui/pages/{id}/carts/{slot}/copy", post(copy_cart))
        .route("/api/ui/pages/{id}/carts/{slot}/end", put(cart_end))
        .route("/api/ui/pages/{id}/carts/{slot}/move", post(move_cart))
        .route("/api/ui/pages/{id}/swap", post(swap))
        .route("/api/ui/groups", put(put_groups))
        .route("/api/ui/undo", post(undo))
        .route("/api/ui/redo", post(redo))
        .route(
            "/api/sounds",
            get(sounds).post(upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/sounds/{id}", put(rename_sound).delete(delete_sound))
        .route("/api/sounds/{id}/audio", get(sound_audio))
        .route("/api/sounds/{id}/peaks", get(sound_peaks))
        .route("/api/rooms/{room}", put(set_room))
        .route("/api/rooms/{room}/play", post(play))
        .route("/api/rooms/{room}/all", post(all))
        .route("/api/rooms/{room}/hand", post(take_hand))
        .route("/api/rooms/{room}/decks/{deck}", post(deck))
}

pub fn bad(code: StatusCode, m: impl Into<String>) -> (StatusCode, String) {
    (code, m.into())
}

pub fn need(s: &App, me: &User, right: &str) -> ApiResult<()> {
    if s.can(me, right) {
        Ok(())
    } else {
        Err(bad(StatusCode::FORBIDDEN, "you are not allowed to do this"))
    }
}

/// L'un de ces droits.
fn need_any(s: &App, me: &User, rights: &[&str]) -> ApiResult<()> {
    if rights.iter().any(|r| s.can(me, r)) {
        Ok(())
    } else {
        need(s, me, rights[0])
    }
}

/// Préparer : ce droit, depuis un poste qui prépare cette régie (None : l'une au moins).
pub fn need_edit(s: &App, me: &User, right: &str, room: Option<&str>) -> ApiResult<()> {
    need(s, me, right)?;
    if s.edits(me, right, room) {
        Ok(())
    } else {
        Err(bad(
            StatusCode::FORBIDDEN,
            "this station does not prepare this control room",
        ))
    }
}

/// Préparer une page : celle d'une régie, ou de toutes.
fn need_page(s: &App, me: &User, right: &str, id: &str) -> ApiResult<()> {
    let room = s.pages.get(id).and_then(|p| s.page_room(&p));
    need_edit(s, me, right, room.as_deref())
}

/// La régie où l'on met une page (vide : toutes).
fn need_room(s: &App, me: &User, right: &str, room: &str) -> ApiResult<()> {
    page_room(s, room)?;
    need_edit(s, me, right, Some(room).filter(|r| !r.is_empty()))
}

/// L'antenne d'une régie : un de ces droits, et seulement depuis un de ses postes.
fn need_station(s: &App, me: &User, rights: &[&str], room: &str) -> ApiResult<Arc<bus::Bus>> {
    let b = s
        .bus(room)
        .ok_or_else(|| bad(StatusCode::NOT_FOUND, "no such control room"))?;
    need_any(s, me, rights)?;
    if s.at(me, room) {
        Ok(b)
    } else if me.station.is_none() {
        Err(bad(
            StatusCode::FORBIDDEN,
            "this computer is not a declared station",
        ))
    } else {
        Err(bad(
            StatusCode::FORBIDDEN,
            "this station has no access to this control room",
        ))
    }
}

/// Une commande d'antenne : la régie est à ce poste (libre, il la prend).
fn need_air(s: &App, me: &User, right: &str, room: &str) -> ApiResult<Arc<bus::Bus>> {
    let b = need_station(s, me, &[right], room)?;
    s.hands
        .claim(room, Hand::of(me))
        .map_err(|h| bad(StatusCode::CONFLICT, format!("in the hands of {}", h.name)))?;
    Ok(b)
}

/// « Prendre la main » : rien ne change à l'antenne.
async fn take_hand(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
) -> ApiResult<StatusCode> {
    need_station(
        &s,
        &me,
        &[rights::PLAY, rights::STOPALL, rights::LEVEL],
        &room,
    )?;
    if let Some(who) = Hand::of(&me) {
        let name = who.name.clone();
        if let Some(old) = s.hands.take(&room, who) {
            tracing::info!("{room}: {name} takes over from {}", old.name);
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

fn err(e: String) -> (StatusCode, String) {
    let code = if e.starts_with("no such") {
        StatusCode::NOT_FOUND
    } else if ["this page is locked", "changed by someone else since"].contains(&e.as_str()) {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    bad(code, e)
}

/// Ce que montrent les écrans : les pages et la bibliothèque (`lib`), ce que font les régies
/// (`live`), ou tout (`state`). Écrit tel quel (pas par une `Value` : les niveaux en `f32`
/// restent courts).
#[derive(Serialize)]
struct Msg {
    t: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pages: Option<Vec<Page>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sounds: Option<Vec<crate::library::Sound>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    groups: Option<Vec<crate::mixer::Group>>,
    /// Combien de pas celui qui regarde peut annuler, rétablir.
    #[serde(skip_serializing_if = "Option::is_none")]
    steps: Option<(usize, usize)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rooms: Option<Vec<bus::Status>>,
    /// Le poste qui commande chaque régie.
    #[serde(skip_serializing_if = "Option::is_none")]
    hands: Option<std::collections::BTreeMap<String, Hand>>,
}

fn msg(s: &App, who: &str, lib: bool, live: bool) -> Msg {
    Msg {
        t: match (lib, live) {
            (true, false) => "lib",
            (false, true) => "live",
            _ => "state",
        },
        pages: lib.then(|| s.pages.list()),
        sounds: lib.then(|| s.lib.list()),
        groups: lib.then(|| s.pages.groups()),
        steps: lib.then(|| s.pages.steps(who)),
        rooms: live.then(|| s.buses().iter().map(|b| b.status()).collect()),
        hands: live.then(|| s.hands.list()),
    }
}

fn text(m: &Msg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

/// Le temps réel : les pages et la bibliothèque à chaque changement, les régies 25 fois par
/// seconde tant qu'elles bougent (une fois par seconde sinon).
async fn live(State(s): State<Arc<App>>, me: User, up: WebSocketUpgrade) -> Response {
    up.on_upgrade(move |sock| push(s, me.key(), sock))
}

async fn push(s: Arc<App>, who: String, sock: WebSocket) {
    let (mut tx, mut rx) = sock.split();
    let mut tick = tokio::time::interval(Duration::from_millis(40));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut seen, mut last, mut quiet) = (0u64, String::new(), 0u32);
    loop {
        tokio::select! {
            m = rx.next() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            },
            _ = tick.tick() => {
                let v = s.version();
                if v != seen {
                    seen = v;
                    let m = text(&msg(&s, &who, true, false));
                    if tx.send(Message::Text(m.into())).await.is_err() {
                        break;
                    }
                }
                let now = text(&msg(&s, &who, false, true));
                quiet += 1;
                if now != last || quiet >= 25 {
                    quiet = 0;
                    if tx.send(Message::Text(now.clone().into())).await.is_err() {
                        break;
                    }
                    last = now;
                }
            }
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PageBody {
    name: Option<String>,
    layout: Option<String>,
    room: Option<String>,
}

fn page_name(n: &str) -> ApiResult<String> {
    let n: String = n.trim().chars().take(40).collect();
    if n.is_empty() {
        Err(bad(StatusCode::BAD_REQUEST, "give a name"))
    } else {
        Ok(n)
    }
}

/// La régie d'une page : une de celles du Core, ou toutes (vide).
fn page_room(s: &App, r: &str) -> ApiResult<()> {
    if r.is_empty() || s.rooms().iter().any(|x| x == r) {
        Ok(())
    } else {
        Err(bad(StatusCode::NOT_FOUND, "no such control room"))
    }
}

async fn new_page(
    State(s): State<Arc<App>>,
    me: User,
    Json(b): Json<PageBody>,
) -> ApiResult<Json<Page>> {
    let room = b.room.unwrap_or_default();
    need_room(&s, &me, rights::PAGES, &room)?;
    let name = page_name(b.name.as_deref().unwrap_or(""))?;
    let out = s
        .pages
        .update_by(&me.key(), |l| {
            let taken: Vec<&str> = l.iter().map(|p| p.id.as_str()).collect();
            let p = Page {
                id: pages::page_id(&name, &taken),
                name,
                room,
                ..Page::default()
            };
            l.push(p.clone());
            Ok(p)
        })
        .map_err(err)?;
    s.touch();
    Ok(Json(out))
}

async fn edit_page(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
    Json(b): Json<PageBody>,
) -> ApiResult<Json<Page>> {
    need_page(&s, &me, rights::PAGES, &id)?;
    let name = b.name.as_deref().map(page_name).transpose()?;
    if b.layout.as_deref().is_some_and(|l| !LAYOUTS.contains(&l)) {
        return Err(bad(StatusCode::BAD_REQUEST, "unknown layout"));
    }
    if let Some(r) = &b.room {
        need_room(&s, &me, rights::PAGES, r)?;
    }
    let p = s
        .pages
        .edit_by(&me.key(), &id, |p| {
            p.editable()?;
            if let Some(n) = name {
                p.name = n;
            }
            if let Some(l) = b.layout {
                p.layout = l;
            }
            if let Some(r) = b.room {
                p.room = r;
            }
            Ok(p.clone())
        })
        .map_err(err)?;
    s.touch();
    Ok(Json(p))
}

async fn delete_page(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
) -> ApiResult<StatusCode> {
    need_page(&s, &me, rights::PAGES_DELETE, &id)?;
    s.pages
        .update_by(&me.key(), |l| {
            let k = l.iter().position(|p| p.id == id).ok_or("no such page")?;
            l[k].editable()?;
            l.remove(k);
            if l.is_empty() {
                l.push(Page {
                    id: "page-1".into(),
                    name: "Page 1".into(),
                    ..Page::default()
                });
            }
            Ok(())
        })
        .map_err(err)?;
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

async fn copy_page(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
) -> ApiResult<Json<Page>> {
    need_page(&s, &me, rights::PAGES, &id)?;
    let p = s
        .pages
        .update_by(&me.key(), |l| pages::copy_page(l, &id))
        .map_err(err)?;
    s.touch();
    Ok(Json(p))
}

async fn copy_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
) -> ApiResult<Json<Cart>> {
    need_page(&s, &me, rights::CARTS, &id)?;
    let c = s
        .pages
        .update_by(&me.key(), |l| pages::copy_cart(l, &id, slot))
        .map_err(err)?;
    s.touch();
    Ok(Json(c))
}

/// Une page et ses sons, en un fichier (`bundle`), écrit pendant qu'il part.
async fn export_page(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
) -> ApiResult<Response> {
    need_edit(&s, &me, rights::PAGES, None)?;
    let (x, name) = blocking(move || Export::new(&s, &id)).await?.map_err(err)?;
    let len = x.len();
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tokio::task::spawn_blocking(move || {
        let w = std::io::BufWriter::with_capacity(1 << 18, Pipe(tx.clone()));
        if let Err(e) = x.write(w) {
            // Coupé avant la fin : le navigateur voit un téléchargement raté.
            let _ = tx.blocking_send(Err(e));
        }
    });
    let body = futures_util::stream::unfold(rx, |mut rx| async { Some((rx.recv().await?, rx)) });
    Response::builder()
        .header("content-type", "application/octet-stream")
        .header("content-length", len)
        .header(
            "content-disposition",
            format!("attachment; filename=\"{name}\""),
        )
        .body(Body::from_stream(body))
        .map_err(|e| bad(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// Écrit vers une réponse en cours.
struct Pipe(tokio::sync::mpsc::Sender<std::io::Result<Vec<u8>>>);

impl std::io::Write for Pipe {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0
            .blocking_send(Ok(b.to_vec()))
            .map_err(|_| std::io::ErrorKind::BrokenPipe)?;
        Ok(b.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ImportQuery {
    name: String,
    room: String,
}

/// Une page exportée, ici ou ailleurs : ses sons d'abord, puis elle.
async fn import_page(
    State(s): State<Arc<App>>,
    me: User,
    Query(q): Query<ImportQuery>,
    body: Body,
) -> ApiResult<Json<Page>> {
    need_room(&s, &me, rights::PAGES, &q.room)?;
    let tmp = s.lib.temp(&pages::new_id());
    receive(&tmp, body).await?;
    let (s2, t2, who) = (s.clone(), tmp.clone(), me.key());
    let res = blocking(move || {
        let f = std::fs::File::open(&t2).map_err(|e| e.to_string())?;
        let f = std::io::BufReader::with_capacity(1 << 18, f);
        bundle::import(&s2, &who, f, &q.name, &q.room, limit(&s2))
    })
    .await;
    let _ = tokio::fs::remove_file(&tmp).await;
    s.touch();
    let p = res?.map_err(err)?;
    tracing::info!("page {} imported by {}", p.id, me.name);
    Ok(Json(p))
}

async fn put_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
    Json(mut c): Json<Cart>,
) -> ApiResult<Json<Cart>> {
    need_page(&s, &me, rights::CARTS, &id)?;
    c.slot = slot;
    let then = c.then.trim();
    if !then.is_empty() && then != "next" && s.pages.find_cart(then).is_none() {
        return Err(bad(StatusCode::BAD_REQUEST, "no such cart"));
    }
    if !c.sound.is_empty() {
        let snd = s
            .lib
            .get(&c.sound)
            .ok_or_else(|| bad(StatusCode::BAD_REQUEST, "no such sound"))?;
        if c.name.trim().is_empty() {
            c.name = snd.name;
        }
    }
    if c.color.is_empty() {
        c.color = pages::COLORS[slot % pages::COLORS.len()].to_string();
    }
    let out = s
        .pages
        .edit_by(&me.key(), &id, |p| {
            p.editable()?;
            p.put(c, pages::new_id)
        })
        .map_err(err)?;
    s.touch();
    Ok(Json(out))
}

async fn delete_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
) -> ApiResult<StatusCode> {
    need_page(&s, &me, rights::CARTS, &id)?;
    s.pages
        .edit_by(&me.key(), &id, |p| {
            p.editable()?;
            p.carts.retain(|c| c.slot != slot);
            Ok(())
        })
        .map_err(err)?;
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SwapBody {
    a: usize,
    b: usize,
}

async fn swap(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
    Json(b): Json<SwapBody>,
) -> ApiResult<StatusCode> {
    need_page(&s, &me, rights::CARTS, &id)?;
    s.pages
        .edit_by(&me.key(), &id, |p| {
            p.editable()?;
            p.swap(b.a, b.b)
        })
        .map_err(err)?;
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct MoveBody {
    page: String,
    /// La case ; None : la première libre.
    slot: Option<usize>,
}

/// Une cartouche glissée vers une autre page.
async fn move_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
    Json(b): Json<MoveBody>,
) -> ApiResult<Json<Value>> {
    need_page(&s, &me, rights::CARTS, &id)?;
    need_page(&s, &me, rights::CARTS, &b.page)?;
    let slot = s
        .pages
        .update_by(&me.key(), |l| {
            pages::move_cart(l, (&id, slot), (&b.page, b.slot))
        })
        .map_err(err)?;
    s.touch();
    Ok(Json(json!({ "slot": slot })))
}

/// Les groupes de cartouches : tous à la fois.
async fn put_groups(
    State(s): State<Arc<App>>,
    me: User,
    Json(l): Json<Vec<crate::mixer::Group>>,
) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::GROUPS, None)?;
    Ok(Json(json!(s.set_groups(l).map_err(err)?)))
}

/// Annule ce que cette personne a changé en dernier ; rend la page à montrer.
async fn undo(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    step(&s, &me, true)
}

async fn redo(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    step(&s, &me, false)
}

fn step(s: &App, me: &User, back: bool) -> ApiResult<Json<Value>> {
    // Il n'annule que ce qu'il a fait lui-même : l'un des droits qui l'ont permis.
    let mine = [rights::CARTS, rights::PAGES, rights::PAGES_DELETE];
    need_any(s, me, &mine)?;
    if !mine.iter().any(|r| s.edits(me, r, None)) {
        need_edit(s, me, rights::CARTS, None)?;
    }
    let out = s.pages.undo(&me.key(), back);
    s.touch();
    out.map(|page| Json(json!({ "page": page }))).map_err(err)
}

/// Exploiter une page, avec ce droit : son poste a l'antenne de la régie (sans poste, le droit
/// suffit).
fn need_use(s: &App, me: &User, right: &str, id: &str) -> ApiResult<()> {
    need(s, me, right)?;
    let room = s.pages.get(id).and_then(|p| s.page_room(&p));
    let at = match &room {
        Some(r) => s.at(me, r),
        None => s.rooms().iter().any(|r| s.at(me, r)),
    };
    if at || me.station.is_none() {
        Ok(())
    } else {
        Err(bad(StatusCode::FORBIDDEN, "you are not allowed to do this"))
    }
}

#[derive(Deserialize)]
struct LockBody {
    locked: bool,
}

/// Le verrou antenne d'une page.
async fn lock_page(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
    Json(b): Json<LockBody>,
) -> ApiResult<StatusCode> {
    if need_page(&s, &me, rights::LOCK, &id).is_err() {
        need_use(&s, &me, rights::LOCK, &id)?;
    }
    s.pages
        .edit(&id, |p| {
            p.locked = b.locked;
            Ok(())
        })
        .map_err(err)?;
    tracing::info!("page {id} locked: {} by {}", b.locked, me.name);
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct EndBody {
    end: End,
}

/// LOOP ou STOP d'une cartouche, sans la lancer (permis sous le verrou antenne).
async fn cart_end(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
    Json(b): Json<EndBody>,
) -> ApiResult<StatusCode> {
    // En exploitant (le droit de lancer), ou en préparant (celui des cases).
    if need_page(&s, &me, rights::CARTS, &id).is_err() {
        need_use(&s, &me, rights::PLAY, &id)?;
    }
    if b.end == End::Next {
        return Err(bad(StatusCode::BAD_REQUEST, "loop or stop"));
    }
    control::set_end(&s, &id, slot, b.end).map_err(err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct JournalQuery {
    from: u64,
    to: Option<u64>,
    limit: Option<usize>,
}

/// Le journal de diffusion (les plus récentes d'abord).
async fn journal(
    State(s): State<Arc<App>>,
    me: User,
    Query(q): Query<JournalQuery>,
) -> ApiResult<Json<Value>> {
    need(&s, &me, rights::JOURNAL)?;
    let l = s.journal.list(
        q.from,
        q.to.unwrap_or(u64::MAX),
        q.limit.unwrap_or(2000).min(20_000),
    );
    Ok(Json(json!({ "entries": l })))
}

async fn sounds(State(s): State<Arc<App>>, _me: User) -> Json<Value> {
    Json(json!({ "sounds": s.lib.list() }))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct UploadQuery {
    name: String,
}

/// Le nom d'un fichier, sans son extension.
pub fn stem(name: &str) -> String {
    let n = match name.trim().rsplit_once('.') {
        Some((a, b)) if !a.is_empty() && (1..=5).contains(&b.len()) => a,
        _ => name.trim(),
    };
    if n.is_empty() { "Son" } else { n }.to_string()
}

/// Garde le corps d'une requête dans un fichier provisoire, effacé si elle est coupée.
async fn receive(to: &std::path::Path, body: Body) -> ApiResult<()> {
    let res = async {
        let e500 = |e: std::io::Error| bad(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        let mut f = tokio::fs::File::create(to).await.map_err(e500)?;
        let mut stream = body.into_data_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|e| bad(StatusCode::BAD_REQUEST, e.to_string()))?;
            f.write_all(&chunk).await.map_err(e500)?;
        }
        f.flush().await.map_err(e500)
    }
    .await;
    if res.is_err() {
        let _ = tokio::fs::remove_file(to).await;
    }
    res
}

/// La limite que donne le Core au dossier des sons (0 : aucune).
fn limit(s: &App) -> u64 {
    s.core
        .runtime()
        .ok()
        .and_then(|v| v["storage"]["sounds"]["limit"].as_u64())
        .unwrap_or(0)
}

/// Un fichier son envoyé tel quel (le corps de la requête), transcodé en 48 kHz.
async fn upload(
    State(s): State<Arc<App>>,
    me: User,
    Query(q): Query<UploadQuery>,
    body: Body,
) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::LIB_IMPORT, None)?;
    let id = pages::new_id();
    let tmp = s.lib.temp(&id);
    receive(&tmp, body).await?;
    add_sound(&s, &me, tmp, id, stem(&q.name)).await.map(Json)
}

/// Fait un son d'un fichier provisoire, effacé ensuite.
pub async fn add_sound(
    s: &Arc<App>,
    me: &User,
    tmp: std::path::PathBuf,
    id: String,
    name: String,
) -> ApiResult<Value> {
    let (s2, t2) = (s.clone(), tmp.clone());
    let res = blocking(move || s2.lib.import(&t2, &id, &name)).await;
    let _ = tokio::fs::remove_file(&tmp).await;
    let snd = res?.map_err(|e| bad(StatusCode::UNSUPPORTED_MEDIA_TYPE, e))?;
    // Un son de trop n'est pas gardé.
    let s2 = s.clone();
    let limit = blocking(move || limit(&s2)).await?;
    let used: u64 = s.lib.list().iter().map(|x| x.size).sum();
    if limit > 0 && used > limit {
        let _ = s.lib.delete(&snd.id);
        return Err(bad(
            StatusCode::INSUFFICIENT_STORAGE,
            "the sound storage is full",
        ));
    }
    tracing::info!("{} imported by {}", snd.name, me.name);
    s.touch();
    Ok(json!(snd))
}

#[derive(Deserialize)]
struct PeaksQuery {
    from: u64,
    to: u64,
}

/// La forme d'onde d'une partie d'un son.
async fn sound_peaks(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    Query(q): Query<PeaksQuery>,
    _me: User,
) -> ApiResult<Json<Value>> {
    let l = blocking(move || s.lib.detail(&id, q.from, q.to))
        .await?
        .map_err(err)?;
    Ok(Json(json!({ "peaks": l })))
}

#[derive(Deserialize)]
struct RenameBody {
    name: String,
}

async fn rename_sound(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
    Json(b): Json<RenameBody>,
) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::LIB_RENAME, None)?;
    let snd = s.lib.rename(&id, &b.name).map_err(err)?;
    s.touch();
    Ok(Json(json!(snd)))
}

async fn delete_sound(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
) -> ApiResult<StatusCode> {
    need_edit(&s, &me, rights::LIB_DELETE, None)?;
    if s.pages.locks(&id) {
        return Err(bad(
            StatusCode::CONFLICT,
            "this sound is used on a locked page",
        ));
    }
    s.lib.delete(&id).map_err(err)?;
    tracing::info!("sound {id} deleted by {}", me.name);
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

/// Le fichier d'un son (WAV), avec ses plages : l'écoute dans la page.
async fn sound_audio(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    _me: User,
    req: axum::extract::Request,
) -> Response {
    use tower::ServiceExt;
    let Some(snd) = s.lib.get(&id) else {
        return (StatusCode::NOT_FOUND, "no such sound").into_response();
    };
    match tower_http::services::ServeFile::new(s.lib.path(&snd))
        .oneshot(req)
        .await
    {
        Ok(r) => r.into_response(),
        Err(e) => match e {},
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct RoomBody {
    mode: Option<Mode>,
    master_db: Option<f32>,
}

/// La lecture d'une régie (superposer, une à la fois), son master. Sa sortie se règle dans le
/// Core (*Réglages › Sound › Sorties*).
async fn set_room(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
    Json(b): Json<RoomBody>,
) -> ApiResult<StatusCode> {
    need_air(&s, &me, rights::LEVEL, &room)?;
    let mut c = s.conf(&room);
    if let Some(m) = b.mode {
        c.mode = m;
    }
    if let Some(db) = b.master_db.filter(|d| d.is_finite()) {
        c.master_db = (db.clamp(-90.0, 6.0) * 10.0).round() / 10.0;
    }
    let s2 = s.clone();
    blocking(move || s2.set_conf(&room, c))
        .await?
        .map_err(err)?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct PlayBody {
    page: String,
    slot: usize,
}

/// Lance une cartouche (ou l'arrête si elle joue).
async fn play(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
    Json(b): Json<PlayBody>,
) -> ApiResult<StatusCode> {
    let bus = need_air(&s, &me, rights::PLAY, &room)?;
    if s.pages.get(&b.page).is_some_and(|p| !s.page_in(&p, &room)) {
        return Err(bad(StatusCode::FORBIDDEN, control::ELSEWHERE));
    }
    let spec = s.spec(&b.page, b.slot, s.who(&me)).map_err(err)?;
    bus.send(Cmd::Toggle(Box::new(spec)));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AllBody {
    cmd: String,
    #[serde(default)]
    ms: Option<u64>,
}

/// Fondu tout, stop tout.
async fn all(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
    Json(b): Json<AllBody>,
) -> ApiResult<StatusCode> {
    let bus = need_air(&s, &me, rights::STOPALL, &room)?;
    bus.send(match b.cmd.as_str() {
        "stop" => Cmd::StopAll,
        "fade" => Cmd::FadeAll(b.ms),
        _ => return Err(bad(StatusCode::BAD_REQUEST, "unknown command")),
    });
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeckBody {
    cmd: String,
    #[serde(default)]
    on: bool,
    #[serde(default)]
    db: f32,
}

/// Une cartouche qui joue : stop, fondu, pause, boucle, fader.
async fn deck(
    State(s): State<Arc<App>>,
    UrlPath((room, id)): UrlPath<(String, u64)>,
    me: User,
    Json(b): Json<DeckBody>,
) -> ApiResult<StatusCode> {
    let bus = need_air(&s, &me, rights::PLAY, &room)?;
    bus.send(match b.cmd.as_str() {
        "stop" => Cmd::Stop(id),
        "fade" => Cmd::Fade(id),
        "pause" => Cmd::Pause(id, b.on),
        "loop" => Cmd::Loop(id, b.on),
        "fader" if b.db.is_finite() => Cmd::Fader(id, b.db),
        _ => return Err(bad(StatusCode::BAD_REQUEST, "unknown command")),
    });
    Ok(StatusCode::NO_CONTENT)
}
