//! L'API d'automatisation (Bitfocus Companion, Stream Deck, automates) : servie par le Core sans
//! session (`[relay] public`) et gardée par la clé de *Réglages › Sound › API*
//! (`Authorization: Bearer <clé>`, ou `?key=<clé>`). Elle n'est pas soumise aux postes de travail.
//!
//! - `POST /api/carts/{page}/{case}/play|stop|toggle|cue|pause`, `…/end?mode=loop|stop`,
//!   `…/fade?ms=2000` : `{page}` est l'identifiant de la page (`journal-20h`), son numéro ou son
//!   nom ; `{case}` le numéro de la case (1 : en haut à gauche), la touche (`F1`) ou
//!   l'identifiant de la cartouche.
//! - `POST /api/stop-all`, `/api/fade-all?ms=`, `/api/pages/{id}/select`.
//! - `GET /api/state`, `GET /api/pages`, `GET /api/events` (WebSocket : l'état à chaque
//!   changement).
//!
//! `?room=` choisit la régie (son nom ou `regie-a`), sinon celle de la page, sinon la première. Les mêmes commandes
//! arrivent par OSC (`osc`).
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path as UrlPath, Query, State,
    },
    http::{HeaderMap, StatusCode},
    response::Response,
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

use crate::{
    bus::{self, Bus, Cmd},
    mixer::{End, Who},
    pages, ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/carts/{page}/{slot}/{cmd}", post(cart).get(cart))
        .route("/api/stop-all", post(stop_all).get(stop_all))
        .route("/api/fade-all", post(fade_all).get(fade_all))
        .route("/api/pages", get(list_pages))
        .route("/api/pages/{id}/select", post(select).get(select))
        .route("/api/state", get(state))
        .route("/api/events", get(events))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Q {
    key: String,
    room: String,
    mode: String,
    ms: Option<u64>,
}

/// Deux chaînes comparées en temps constant.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn check(s: &App, h: &HeaderMap, q: &Q) -> ApiResult<()> {
    let key = s.settings().api_key;
    let given = h
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or(&q.key)
        .trim();
    if key.len() >= 16 && same(given, &key) {
        Ok(())
    } else {
        Err((StatusCode::UNAUTHORIZED, "a valid key is needed".into()))
    }
}

/// Une clé neuve (32 caractères hexadécimaux).
pub fn new_key() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = std::io::Read::read_exact(&mut f, &mut b);
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Ce qu'on fait d'une cartouche.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Play,
    Stop,
    Toggle,
    Cue,
    Pause,
    End(End),
    Fade(Option<u64>),
}

impl Act {
    pub fn parse(cmd: &str, mode: &str, ms: Option<u64>) -> Result<Act, String> {
        Ok(match cmd {
            "play" => Act::Play,
            "stop" => Act::Stop,
            "toggle" => Act::Toggle,
            "cue" => Act::Cue,
            "pause" => Act::Pause,
            "fade" => Act::Fade(ms),
            "end" => Act::End(match mode {
                "loop" => End::Loop,
                "stop" => End::Stop,
                _ => return Err("mode: loop or stop".into()),
            }),
            _ => return Err("unknown command".into()),
        })
    }
}

/// La régie nommée (son nom ou celui de son flux), sinon la première.
pub fn room_of(s: &App, room: &str) -> Result<Arc<Bus>, String> {
    let room = room.trim();
    let buses = s.buses();
    if room.is_empty() {
        return buses.first().cloned().ok_or("no such control room".into());
    }
    buses
        .iter()
        .find(|b| b.room == room || bus::slug(&b.room) == pages::slug(room))
        .cloned()
        .ok_or("no such control room".into())
}

pub const ELSEWHERE: &str = "this page belongs to another control room";

/// La régie où agit une commande sur une page : celle nommée, sinon celle de la page, sinon la
/// première.
pub fn room_for(s: &App, room: &str, page: &str) -> Result<Arc<Bus>, String> {
    let p = s.pages.resolve(page).ok_or("no such page")?;
    if room.trim().is_empty() {
        return room_of(s, &s.page_room(&p).unwrap_or_default());
    }
    let b = room_of(s, room)?;
    if s.page_in(&p, &b.room) {
        Ok(b)
    } else {
        Err(ELSEWHERE.into())
    }
}

/// LOOP ou STOP d'une cartouche : gardé avec elle, et la lecture en cours suit. Pas soumis au
/// verrou antenne (c'est de l'exploitation).
pub fn set_end(s: &App, page: &str, slot: usize, end: End) -> Result<(), String> {
    let cart = s.pages.edit(page, |p| {
        let c = p
            .carts
            .iter_mut()
            .find(|c| c.slot == slot)
            .ok_or("no such cart")?;
        c.normalize();
        c.end = end;
        Ok(c.id.clone())
    })?;
    s.touch();
    for b in s.buses() {
        b.send(Cmd::LoopCart(cart.clone(), end == End::Loop));
    }
    Ok(())
}

/// Une commande sur une cartouche, sur la régie `bus`.
pub fn run_cart(
    s: &App,
    bus: &Bus,
    page: &str,
    sel: &str,
    act: Act,
    who: Who,
) -> Result<(), String> {
    let p = s.pages.resolve(page).ok_or("no such page")?;
    let c = p.find(sel).ok_or("no such cart")?.clone();
    match act {
        Act::Play | Act::Toggle => {
            let spec = Box::new(s.spec(&p.id, c.slot, who)?);
            bus.send(if act == Act::Play {
                Cmd::Play(spec)
            } else {
                Cmd::Toggle(spec)
            });
        }
        Act::Cue => {
            s.spec(&p.id, c.slot, who)?;
            bus.send(Cmd::Cue(p.id.clone(), c.slot, c.id));
        }
        Act::Stop => bus.send(Cmd::StopCart(c.id)),
        Act::Pause => bus.send(Cmd::PauseCart(c.id)),
        Act::Fade(ms) => bus.send(Cmd::FadeCart(c.id, ms)),
        Act::End(e) => set_end(s, &p.id, c.slot, e)?,
    }
    Ok(())
}

/// La page montrée sur les écrans d'une régie.
pub fn select_page(s: &App, bus: &Bus, page: &str) -> Result<(), String> {
    let p = s.pages.resolve(page).ok_or("no such page")?;
    bus.select(&p.id);
    Ok(())
}

fn api_who(by: &str) -> Who {
    Who {
        by: by.into(),
        ..Who::default()
    }
}

fn fail(e: String) -> (StatusCode, String) {
    let code = if e.starts_with("no such") {
        StatusCode::NOT_FOUND
    } else {
        StatusCode::BAD_REQUEST
    };
    (code, e)
}

fn ok() -> Json<Value> {
    Json(json!({ "ok": true }))
}

async fn cart(
    State(s): State<Arc<App>>,
    UrlPath((page, slot, cmd)): UrlPath<(String, String, String)>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    check(&s, &h, &q)?;
    let act = Act::parse(&cmd, &q.mode, q.ms).map_err(fail)?;
    let bus = room_for(&s, &q.room, &page).map_err(fail)?;
    tracing::info!("api: {cmd} {page}/{slot} on {}", bus.room);
    run_cart(&s, &bus, &page, &slot, act, api_who("api")).map_err(fail)?;
    Ok(ok())
}

async fn stop_all(
    State(s): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    check(&s, &h, &q)?;
    room_of(&s, &q.room).map_err(fail)?.send(Cmd::StopAll);
    Ok(ok())
}

async fn fade_all(
    State(s): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    check(&s, &h, &q)?;
    room_of(&s, &q.room).map_err(fail)?.send(Cmd::FadeAll(q.ms));
    Ok(ok())
}

async fn select(
    State(s): State<Arc<App>>,
    UrlPath(id): UrlPath<String>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    check(&s, &h, &q)?;
    let bus = room_for(&s, &q.room, &id).map_err(fail)?;
    select_page(&s, &bus, &id).map_err(fail)?;
    Ok(ok())
}

/// Les pages et leurs cartouches, telles que les désigne l'API.
fn pages_view(s: &App) -> Vec<Value> {
    let groups = s.pages.groups();
    s.pages
        .list()
        .iter()
        .map(|p| {
            let carts: Vec<Value> = p
                .carts
                .iter()
                .filter(|c| c.slot < p.slots())
                .map(|c| {
                    let snd = s.lib.get(&c.sound);
                    let file = snd.as_ref().map_or(0, |x| x.dur_ms);
                    let start = c.start_ms.min(file);
                    let end = c.end_ms.unwrap_or(file).clamp(start, file);
                    json!({
                        "slot": c.slot + 1,
                        "id": c.id,
                        "key": c.key,
                        "name": if c.name.is_empty() { snd.map(|x| x.name).unwrap_or_default() } else { c.name.clone() },
                        "durMs": end - start,
                        "end": c.end,
                        "then": c.then,
                        "click": c.click,
                        "group": groups.iter().find(|g| g.id == c.group).map_or("", |g| g.name.as_str()),
                        "gainDb": c.level_db,
                        "fadeInMs": c.fade_in_ms,
                        "fadeOutMs": c.fade_out_ms,
                    })
                })
                .collect();
            json!({ "id": p.id, "name": p.name, "layout": p.layout, "locked": p.locked, "room": s.page_room(p).unwrap_or_default(), "carts": carts })
        })
        .collect()
}

/// L'état de chaque régie : ce qui joue, ce qui est prêt, sa page.
fn rooms_view(s: &App) -> Vec<Value> {
    s.buses()
        .iter()
        .map(|b| {
            let st = b.status();
            let playing: Vec<Value> = st
                .decks
                .iter()
                .map(|d| {
                    json!({
                        "id": d.id, "page": d.page, "slot": d.slot + 1, "cart": d.cart, "name": d.name,
                        "posMs": d.pos_ms, "durMs": d.dur_ms, "leftMs": d.dur_ms.saturating_sub(d.pos_ms),
                        "loop": d.looping, "paused": d.paused, "fading": d.fading,
                    })
                })
                .collect();
            let cued: Vec<Value> = st
                .cued
                .iter()
                .map(|(p, slot)| json!({ "page": p, "slot": slot + 1 }))
                .collect();
            json!({
                "id": bus::slug(&b.room),
                "name": b.room,
                "output": s.dests.outputs_of(&b.room).into_iter().next().unwrap_or_default(),
                "mode": st.conf.mode,
                "page": st.page.map(|p| p.0),
                "playing": playing,
                "cued": cued,
            })
        })
        .collect()
}

fn state_view(s: &App) -> Value {
    json!({ "rooms": rooms_view(s), "pages": pages_view(s) })
}

async fn state(
    State(s): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    // Une personne que nomme le Core (un autre plugin, en son nom), ou la clé.
    if crate::user::User::from_headers(&h).is_none() {
        check(&s, &h, &q)?;
    }
    Ok(Json(state_view(&s)))
}

async fn list_pages(
    State(s): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<Q>,
) -> ApiResult<Json<Value>> {
    check(&s, &h, &q)?;
    Ok(Json(json!({ "pages": pages_view(&s) })))
}

/// Le flux d'événements : l'état à la connexion, puis à chaque changement (10 fois par seconde
/// au plus).
async fn events(
    State(s): State<Arc<App>>,
    h: HeaderMap,
    Query(q): Query<Q>,
    up: WebSocketUpgrade,
) -> ApiResult<Response> {
    check(&s, &h, &q)?;
    Ok(up.on_upgrade(move |sock| push(s, sock)))
}

async fn push(s: Arc<App>, sock: WebSocket) {
    let (mut tx, mut rx) = sock.split();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last = String::new();
    loop {
        tokio::select! {
            m = rx.next() => match m {
                None | Some(Err(_)) | Some(Ok(Message::Close(_))) => break,
                _ => {}
            },
            _ = tick.tick() => {
                let now = json!({ "t": "state", "rooms": rooms_view(&s), "pages": pages_view(&s) }).to_string();
                if now != last {
                    if tx.send(Message::Text(now.clone().into())).await.is_err() {
                        break;
                    }
                    last = now;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_acts() {
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        let k = new_key();
        assert_eq!(k.len(), 32);
        assert_ne!(k, new_key());
        assert_eq!(Act::parse("end", "loop", None), Ok(Act::End(End::Loop)));
        assert_eq!(Act::parse("fade", "", Some(500)), Ok(Act::Fade(Some(500))));
        assert!(Act::parse("end", "", None).is_err());
        assert!(Act::parse("rewind", "", None).is_err());
    }
}
