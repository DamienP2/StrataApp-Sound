//! Ce que Sound dit au Core : ses réglages (`GET/PUT /strata/settings` : ses sorties par régie,
//! montrées dans Production › Régies) et le Core qui dit que ses réglages pour Sound ont changé.
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;

use crate::{blocking, user::User, ApiResult, App, Room};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/strata/settings", get(get_settings).put(put_settings))
        .route("/strata/changed", post(changed))
}

async fn changed(State(s): State<Arc<App>>) -> StatusCode {
    s.core.forget();
    s.dests.poke();
    StatusCode::NO_CONTENT
}

/// Le nom d'un type de destination.
pub fn kind_label(kind: &str) -> String {
    match kind {
        "sdi" => "SDI".into(),
        "ndi" => "NDI".into(),
        "2110" => "ST 2110".into(),
        "stream" => "Stream".into(),
        k => k.to_uppercase(),
    }
}

fn doc(s: &App, fr: bool, dests: &[Value]) -> Value {
    let w = |en: &'static str, f: &'static str| if fr { f } else { en };
    let options: Vec<Value> = dests
        .iter()
        .filter_map(|d| {
            let id = d["id"].as_str()?;
            let label = d["name"].as_str().unwrap_or(id);
            let group = kind_label(d["kind"].as_str().unwrap_or(""));
            Some(json!({ "value": id, "label": label, "group": group, "kind": "output" }))
        })
        .collect();
    json!({ "sections": [
        {
            "id": "rooms",
            "place": "newsroom/rooms",
            "name": w("Control rooms", "Régies"),
            "icon": "sliders-horizontal",
            "cards": [{
                "title": "Sound",
                "icon": "radio",
                "fields": [
                    { "key": "rooms", "type": "sets", "label": "", "value": s.settings().rooms, "options": options, "placeholder": w("Control room A", "Régie A") },
                ],
            }],
        },
    ]})
}

fn speaks_french(me: &User) -> bool {
    me.lang.is_empty() || me.lang.starts_with("fr")
}

fn admin(me: &User) -> ApiResult<()> {
    if me.admin {
        Ok(())
    } else {
        Err((
            StatusCode::FORBIDDEN,
            "only the server administrators".into(),
        ))
    }
}

async fn dests(s: &Arc<App>) -> Vec<Value> {
    let s = s.clone();
    blocking(move || {
        s.core
            .destinations()
            .map(|l| l.to_vec())
            .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

async fn get_settings(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    admin(&me)?;
    let d = dests(&s).await;
    Ok(Json(doc(&s, speaks_french(&me), &d)))
}

#[derive(Deserialize)]
struct Put {
    #[serde(default)]
    values: Map<String, Value>,
}

async fn put_settings(
    State(s): State<Arc<App>>,
    me: User,
    Json(b): Json<Put>,
) -> ApiResult<Json<Value>> {
    admin(&me)?;
    let mut c = s.settings();
    if let Some(v) = b.values.get("rooms") {
        c.rooms = serde_json::from_value::<Vec<Room>>(v.clone()).map_err(|e| {
            (
                StatusCode::BAD_REQUEST,
                json!({ "error": e.to_string() }).to_string(),
            )
        })?;
    }
    s.set_settings(c)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    tracing::info!("settings changed by {} (in the Core)", me.name);
    let d = dests(&s).await;
    Ok(Json(doc(&s, speaks_french(&me), &d)))
}
