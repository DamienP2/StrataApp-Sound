//! Ce que Sound dit au Core : ses réglages (`GET/PUT /strata/settings` : ses régies, reçues de
//! Production › Régies ; l'API d'automatisation et OSC), ses régies à qui le Core donne leurs
//! sorties (`/strata/outputs`) et le Core qui dit que ses réglages pour Sound ont changé.
use axum::{
    extract::State,
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::sync::Arc;

use crate::{user::User, ApiResult, App, Room};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/strata/settings", get(get_settings).put(put_settings))
        .route("/strata/changed", post(changed))
        .route("/strata/outputs", get(outputs))
}

/// Les régies, à qui le Core donne leurs sorties (lues par le Core, depuis la machine).
async fn outputs(State(s): State<Arc<App>>) -> Json<Value> {
    Json(crate::dests::channels(&s))
}

async fn changed(State(s): State<Arc<App>>) -> StatusCode {
    s.core.forget();
    s.dests.poke();
    StatusCode::NO_CONTENT
}

/// L'adresse publique de Sound (`STRATA_APP_URL`), finie par `/`.
fn base_url() -> String {
    let u = std::env::var("STRATA_APP_URL").unwrap_or_default();
    let u = u.trim();
    if u.is_empty() {
        "http://<serveur>:18106/".into()
    } else if u.ends_with('/') {
        u.to_string()
    } else {
        format!("{u}/")
    }
}

fn doc(s: &App, fr: bool) -> Value {
    let w = |en: &'static str, f: &'static str| if fr { f } else { en };
    let set = s.settings();
    let base = base_url();
    let page = s
        .pages
        .list()
        .first()
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "page-1".into());
    let url = |key: &str, label: &str, path: &str| {
        let value = format!("{base}{path}");
        json!({ "key": format!("url.{key}"), "type": "text", "label": label, "value": value })
    };
    let cart = format!("api/carts/{page}/1");
    let mut addresses: Vec<Value> = [
        ("play", "Play", "Lancer", ""),
        ("stop", "Stop", "Arrêter", ""),
        ("toggle", "Toggle (a click)", "Basculer (un clic)", ""),
        ("pause", "Pause / resume", "Pause / reprise", ""),
        ("cue", "Cue", "Prête", ""),
        ("end", "LOOP / STOP", "LOOP / STOP", "?mode=loop"),
        ("fade", "Fade", "Fondu", "?ms=2000"),
    ]
    .into_iter()
    .map(|(k, en, f, q)| url(k, w(en, f), &format!("{cart}/{k}{q}")))
    .collect();
    let select = format!("api/pages/{page}/select");
    for (k, en, f, path) in [
        ("stop-all", "Stop all", "Stop tout", "api/stop-all"),
        ("fade-all", "Fade all", "Fondu tout", "api/fade-all?ms=2000"),
        ("select", "Show a page", "Montrer une page", &select),
        ("state", "State (GET)", "État (GET)", "api/state"),
        ("events", "Events", "Événements", "api/events?key=<clé>"),
    ] {
        addresses.push(url(k, w(en, f), path));
    }
    let ids: Vec<String> = s
        .pages
        .list()
        .iter()
        .map(|p| format!("{} : {}", p.id, p.name))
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
                    { "key": "rooms", "type": "sets", "label": "", "value": set.rooms, "options": [], "placeholder": w("Control room A", "Régie A") },
                ],
            }],
        },
        {
            "id": "api",
            "name": "API",
            "icon": "key-round",
            "description": w(
                "Bitfocus Companion, Stream Deck, an automation system: the carts without the interface.",
                "Bitfocus Companion, Stream Deck, un automate : les cartouches sans l'interface.",
            ),
            "cards": [
                {
                    "title": w("Key", "Clé"),
                    "icon": "key-round",
                    "description": w(
                        "Each call carries the key: the header Authorization: Bearer <key>, or ?key=<key> in the address. The Core lets these addresses through without a session and passes the key on to Sound. Not bound to the workstations: a call goes on air.",
                        "Chaque appel porte la clé : l'en-tête Authorization: Bearer <clé>, ou ?key=<clé> dans l'adresse. Le Core laisse passer ces adresses sans session et transmet la clé à Sound. Pas soumis aux postes de travail : un appel part à l'antenne.",
                    ),
                    "fields": [
                        { "key": "apiKey", "type": "text", "label": w("Key", "Clé"), "value": set.api_key,
                          "hint": w("Empty: a new key", "Vide : une nouvelle clé") },
                    ],
                },
                {
                    "title": w("Addresses", "Adresses"),
                    "icon": "cast",
                    "description": w(
                        "POST (or GET). {page}: the id of the page, its number or its name; the case: its number (1: top left) or its key (F1). ?room=<control room>: another one than the first.",
                        "POST (ou GET). La page : son identifiant, son numéro ou son nom ; la case : son numéro (1 : en haut à gauche) ou sa touche (F1). ?room=<régie> : une autre que la première.",
                    ),
                    "fields": addresses,
                },
                {
                    "title": w("Pages", "Pages"),
                    "icon": "settings",
                    "fields": [
                        { "key": "url.pages", "type": "text", "label": w("Ids", "Identifiants"), "value": ids.join(" · ") },
                    ],
                },
                {
                    "title": "OSC",
                    "icon": "activity",
                    "description": w(
                        "The same commands over UDP, without a key (a control room network only): /carts/<page>/<case>/play, …/end \"loop\", …/fade 2000, /stop-all, /fade-all, /pages/<page>/select; /rooms/<control room>/… for another one. Also the way in for GPIs (through a GPI to OSC box).",
                        "Les mêmes commandes en UDP, sans clé (sur le réseau de la régie seulement) : /carts/<page>/<case>/play, …/end \"loop\", …/fade 2000, /stop-all, /fade-all, /pages/<page>/select ; /rooms/<régie>/… pour une autre. C'est aussi l'entrée des GPI (par un boîtier GPI vers OSC).",
                    ),
                    "fields": [
                        { "key": "osc", "type": "switch", "label": w("OSC open", "OSC ouvert"), "value": set.osc },
                        { "key": "oscPort", "type": "number", "label": w("UDP port", "Port UDP"), "value": set.osc_port, "min": 1024, "max": 65535 },
                    ],
                },
            ],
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

async fn get_settings(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    admin(&me)?;
    Ok(Json(doc(&s, speaks_french(&me))))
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
    let fail = |e: String| (StatusCode::BAD_REQUEST, json!({ "error": e }).to_string());
    let mut c = s.settings();
    for (k, v) in &b.values {
        match k.as_str() {
            "rooms" => {
                c.rooms = serde_json::from_value::<Vec<Room>>(v.clone())
                    .map_err(|e| fail(e.to_string()))?;
            }
            "apiKey" => c.api_key = v.as_str().unwrap_or("").to_string(),
            "osc" => c.osc = v.as_bool().unwrap_or(false),
            "oscPort" => {
                let p = v
                    .as_u64()
                    .or_else(|| v.as_str().and_then(|x| x.trim().parse().ok()))
                    .unwrap_or(0);
                c.osc_port = u16::try_from(p).unwrap_or(0);
            }
            _ => {}
        }
    }
    s.set_settings(c)
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    tracing::info!("settings changed by {} (in the Core)", me.name);
    Ok(Json(doc(&s, speaks_french(&me))))
}
