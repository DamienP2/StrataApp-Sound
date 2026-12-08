//! L'API de l'interface : les pages et leurs cartouches, la bibliothèque, ce que fait chaque
//! régie (lancer, arrêter, fondre, sa sortie), et le WebSocket qui montre tout cela à tous en
//! temps réel.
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

use crate::{
    blocking,
    bus::{self, Cmd},
    mixer::Mode,
    pages::{self, Cart, Page, LAYOUTS},
    user::User,
    ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/live", get(live))
        .route("/api/state", get(state))
        .route("/api/destinations", get(destinations))
        .route("/api/pages", post(new_page))
        .route("/api/pages/{id}", put(edit_page).delete(delete_page))
        .route(
            "/api/pages/{id}/carts/{slot}",
            put(put_cart).delete(delete_cart),
        )
        .route("/api/pages/{id}/swap", post(swap))
        .route(
            "/api/sounds",
            get(sounds).post(upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/api/sounds/{id}", put(rename_sound).delete(delete_sound))
        .route("/api/sounds/{id}/audio", get(sound_audio))
        .route("/api/rooms/{room}", put(set_room))
        .route("/api/rooms/{room}/play", post(play))
        .route("/api/rooms/{room}/all", post(all))
        .route("/api/rooms/{room}/decks/{deck}", post(deck))
}

fn bad(code: StatusCode, m: impl Into<String>) -> (StatusCode, String) {
    (code, m.into())
}

fn need(s: &App, me: &User, right: &str) -> ApiResult<()> {
    if s.can(me, right) {
        Ok(())
    } else {
        Err(bad(StatusCode::FORBIDDEN, "you are not allowed to do this"))
    }
}

/// L'antenne d'une régie : le droit, et seulement depuis un de ses postes.
fn need_air(s: &App, me: &User, room: &str) -> ApiResult<Arc<bus::Bus>> {
    let b = s
        .bus(room)
        .ok_or_else(|| bad(StatusCode::NOT_FOUND, "no such control room"))?;
    need(s, me, "sound.play")?;
    if s.on_air(me, room) {
        Ok(b)
    } else if me.station.is_none() {
        Err(bad(
            StatusCode::FORBIDDEN,
            "this computer is not a workstation of a control room",
        ))
    } else {
        Err(bad(
            StatusCode::FORBIDDEN,
            "this workstation is not in this control room",
        ))
    }
}

fn err(e: String) -> (StatusCode, String) {
    let code = if e.starts_with("no such") {
        StatusCode::NOT_FOUND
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
    rooms: Option<Vec<bus::Status>>,
}

fn msg(s: &App, lib: bool, live: bool) -> Msg {
    Msg {
        t: match (lib, live) {
            (true, false) => "lib",
            (false, true) => "live",
            _ => "state",
        },
        pages: lib.then(|| s.pages.list()),
        sounds: lib.then(|| s.lib.list()),
        rooms: live.then(|| s.buses().iter().map(|b| b.status()).collect()),
    }
}

fn text(m: &Msg) -> String {
    serde_json::to_string(m).unwrap_or_default()
}

async fn state(State(s): State<Arc<App>>, _me: User) -> Json<Msg> {
    Json(msg(&s, true, true))
}

/// Le temps réel : les pages et la bibliothèque à chaque changement, les régies 25 fois par
/// seconde tant qu'elles bougent (une fois par seconde sinon).
async fn live(State(s): State<Arc<App>>, _me: User, up: WebSocketUpgrade) -> Response {
    up.on_upgrade(move |sock| push(s, sock))
}

async fn push(s: Arc<App>, sock: WebSocket) {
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
                    let m = text(&msg(&s, true, false));
                    if tx.send(Message::Text(m.into())).await.is_err() {
                        break;
                    }
                }
                let now = text(&msg(&s, false, true));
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

/// Les sorties que Sound peut utiliser, avec la régie de chacune.
async fn destinations(State(s): State<Arc<App>>, _me: User) -> ApiResult<Json<Value>> {
    let s2 = s.clone();
    let l = blocking(move || s2.core.destinations())
        .await?
        .map_err(|e| bad(StatusCode::BAD_GATEWAY, e))?;
    let set = s.settings();
    let v: Vec<Value> = l
        .iter()
        .filter_map(|d| {
            let id = d["id"].as_str()?;
            let room = set
                .rooms
                .iter()
                .find(|r| r.items.iter().any(|i| i == id))
                .map(|r| r.name.clone());
            Some(json!({
                "id": id,
                "name": d["name"].as_str().unwrap_or(id),
                "kind": crate::strata::kind_label(d["kind"].as_str().unwrap_or("")),
                "room": room,
            }))
        })
        .collect();
    Ok(Json(json!({ "destinations": v })))
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct PageBody {
    name: Option<String>,
    layout: Option<String>,
}

fn page_name(n: &str) -> ApiResult<String> {
    let n: String = n.trim().chars().take(40).collect();
    if n.is_empty() {
        Err(bad(StatusCode::BAD_REQUEST, "give a name"))
    } else {
        Ok(n)
    }
}

async fn new_page(
    State(s): State<Arc<App>>,
    me: User,
    Json(b): Json<PageBody>,
) -> ApiResult<Json<Page>> {
    need(&s, &me, "sound.edit")?;
    let p = Page {
        id: pages::new_id(),
        name: page_name(b.name.as_deref().unwrap_or(""))?,
        ..Page::default()
    };
    let out = p.clone();
    s.pages
        .update(|l| {
            l.push(p);
            Ok(())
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
    need(&s, &me, "sound.edit")?;
    let name = b.name.as_deref().map(page_name).transpose()?;
    if b.layout.as_deref().is_some_and(|l| !LAYOUTS.contains(&l)) {
        return Err(bad(StatusCode::BAD_REQUEST, "unknown layout"));
    }
    let p = s
        .pages
        .edit(&id, |p| {
            if let Some(n) = name {
                p.name = n;
            }
            if let Some(l) = b.layout {
                p.layout = l;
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
    need(&s, &me, "sound.edit")?;
    s.pages
        .update(|l| {
            let k = l.iter().position(|p| p.id == id).ok_or("no such page")?;
            l.remove(k);
            if l.is_empty() {
                l.push(Page {
                    id: pages::new_id(),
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

async fn put_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
    Json(mut c): Json<Cart>,
) -> ApiResult<Json<Cart>> {
    need(&s, &me, "sound.edit")?;
    c.slot = slot;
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
        .edit(&id, |p| p.put(c, pages::new_id))
        .map_err(err)?;
    s.touch();
    Ok(Json(out))
}

async fn delete_cart(
    State(s): State<Arc<App>>,
    UrlPath((id, slot)): UrlPath<(String, usize)>,
    me: User,
) -> ApiResult<StatusCode> {
    need(&s, &me, "sound.edit")?;
    s.pages
        .edit(&id, |p| {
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
    need(&s, &me, "sound.edit")?;
    s.pages.edit(&id, |p| p.swap(b.a, b.b)).map_err(err)?;
    s.touch();
    Ok(StatusCode::NO_CONTENT)
}

async fn sounds(State(s): State<Arc<App>>, _me: User) -> Json<Value> {
    Json(json!({ "sounds": s.lib.list() }))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct UploadQuery {
    name: String,
}

/// Un fichier son envoyé tel quel (le corps de la requête), transcodé en 48 kHz.
async fn upload(
    State(s): State<Arc<App>>,
    me: User,
    Query(q): Query<UploadQuery>,
    body: Body,
) -> ApiResult<Json<Value>> {
    need(&s, &me, "sound.edit")?;
    let name = match q.name.trim().rsplit_once('.') {
        Some((a, b)) if !a.is_empty() && (1..=5).contains(&b.len()) => a.to_string(),
        _ => q.name.trim().to_string(),
    };
    let name = if name.is_empty() { "Son".into() } else { name };
    let id = pages::new_id();
    let tmp = s.lib.dir.join(format!(".up-{id}"));
    let e500 = |e: std::io::Error| bad(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    let mut f = tokio::fs::File::create(&tmp).await.map_err(e500)?;
    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = match chunk {
            Ok(c) => c,
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                return Err(bad(StatusCode::BAD_REQUEST, e.to_string()));
            }
        };
        if let Err(e) = f.write_all(&chunk).await {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e500(e));
        }
    }
    f.flush().await.map_err(e500)?;
    drop(f);
    let s2 = s.clone();
    let t2 = tmp.clone();
    let res = blocking(move || s2.lib.import(&t2, &id, &name)).await?;
    let _ = tokio::fs::remove_file(&tmp).await;
    let snd = res.map_err(|e| bad(StatusCode::UNSUPPORTED_MEDIA_TYPE, e))?;
    // La limite que donne le Core au dossier des sons : un son de trop n'est pas gardé.
    let s2 = s.clone();
    let limit = blocking(move || {
        s2.core
            .runtime()
            .ok()
            .and_then(|v| v["storage"]["sounds"]["limit"].as_u64())
    })
    .await?
    .unwrap_or(0);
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
    Ok(Json(json!(snd)))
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
    need(&s, &me, "sound.edit")?;
    let snd = s.lib.rename(&id, &b.name).map_err(err)?;
    s.touch();
    Ok(Json(json!(snd)))
}

async fn delete_sound(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    me: User,
) -> ApiResult<StatusCode> {
    need(&s, &me, "sound.edit")?;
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
    output: Option<String>,
    mode: Option<Mode>,
    master_db: Option<f32>,
}

/// La sortie d'une régie, sa lecture (superposer, une à la fois), son master.
async fn set_room(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
    Json(b): Json<RoomBody>,
) -> ApiResult<StatusCode> {
    need_air(&s, &me, &room)?;
    let mut c = s.conf(&room);
    if let Some(o) = b.output {
        c.output = o.trim().to_string();
    }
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
    let bus = need_air(&s, &me, &room)?;
    let spec = s.spec(&b.page, b.slot).map_err(err)?;
    bus.send(Cmd::Toggle(Box::new(spec)));
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AllBody {
    cmd: String,
}

/// Fondu tout, stop tout.
async fn all(
    State(s): State<Arc<App>>,
    UrlPath(room): UrlPath<String>,
    me: User,
    Json(b): Json<AllBody>,
) -> ApiResult<StatusCode> {
    let bus = need_air(&s, &me, &room)?;
    bus.send(match b.cmd.as_str() {
        "stop" => Cmd::StopAll,
        "fade" => Cmd::FadeAll,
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

/// Une cartouche qui joue : stop, fondu, boucle, fader.
async fn deck(
    State(s): State<Arc<App>>,
    UrlPath((room, id)): UrlPath<(String, u64)>,
    me: User,
    Json(b): Json<DeckBody>,
) -> ApiResult<StatusCode> {
    let bus = need_air(&s, &me, &room)?;
    bus.send(match b.cmd.as_str() {
        "stop" => Cmd::Stop(id),
        "fade" => Cmd::Fade(id),
        "loop" => Cmd::Loop(id, b.on),
        "fader" if b.db.is_finite() => Cmd::Fader(id, b.db),
        _ => return Err(bad(StatusCode::BAD_REQUEST, "unknown command")),
    });
    Ok(StatusCode::NO_CONTENT)
}
