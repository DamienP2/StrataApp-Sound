//! Les serveurs de fichiers où Sound prend des sons (*Réglages › Sound › Fichiers* du Core,
//! `[reads]`) : on y parcourt les dossiers, le Core rapatrie le fichier choisi, il est transcodé
//! comme un son envoyé d'un poste.
//!
//! `GET /api/ui/files` → `{servers: [{id, name}]}` ;
//! `GET /api/ui/files/{server}?dir=` → `{entries: [{name, dir, size}]}` (dossiers, sons) ;
//! `POST /api/ui/files/{server}/import {dir, name}` → le son.
use axum::{
    extract::{Path as UrlPath, Query, State},
    http::StatusCode,
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{path::Path, sync::Arc, time::Duration};

use crate::{
    api::{add_sound, bad, need_edit, stem},
    blocking,
    core::{encode, segment},
    pages, rights,
    user::User,
    ApiResult, App,
};

pub fn routes() -> Router<Arc<App>> {
    Router::new()
        .route("/api/ui/files", get(servers))
        .route("/api/ui/files/{server}", get(entries))
        .route("/api/ui/files/{server}/import", post(import))
}

const AUDIO: [&str; 15] = [
    "wav", "wave", "mp3", "aac", "m4a", "flac", "ogg", "oga", "opus", "aif", "aiff", "mp2", "wma",
    "ac3", "caf",
];

fn is_sound(name: &str) -> bool {
    !name.starts_with('.')
        && name
            .rsplit_once('.')
            .is_some_and(|(_, x)| AUDIO.contains(&x.to_ascii_lowercase().as_str()))
}

/// Un dossier là-bas : relatif, sans `..`.
fn clean_dir(dir: &str) -> ApiResult<String> {
    let d = dir.trim_matches('/');
    if d.split(['/', '\\']).any(|p| p == "..") || d.chars().any(char::is_control) {
        return Err(bad(StatusCode::BAD_REQUEST, "the folder is not valid"));
    }
    Ok(d.to_string())
}

fn down(e: String) -> (StatusCode, String) {
    tracing::warn!("file server: {e}");
    bad(StatusCode::BAD_GATEWAY, "the file server does not answer")
}

async fn servers(State(s): State<Arc<App>>, me: User) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::LIB_IMPORT, None)?;
    // Sans le Core : aucun serveur, on importe du poste.
    let l: Vec<Value> = blocking(move || s.core.runtime())
        .await?
        .ok()
        .and_then(|v| v["reads"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .map(|x| json!({ "id": x["id"], "name": x["name"] }))
        .collect();
    Ok(Json(json!({ "servers": l })))
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Place {
    dir: String,
    name: String,
}

async fn entries(
    State(s): State<Arc<App>>,
    UrlPath(server): UrlPath<String>,
    Query(q): Query<Place>,
    me: User,
) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::LIB_IMPORT, None)?;
    let dir = clean_dir(&q.dir)?;
    let path = format!(
        "/api/apps/{}/reads/{}?dir={}",
        encode(&s.app_id),
        segment(&server),
        segment(&dir)
    );
    let v = blocking(move || s.core.long_get(&path, 40))
        .await?
        .map_err(down)?;
    let mut l = v["entries"].as_array().cloned().unwrap_or_default();
    l.retain(|e| {
        let name = e["name"].as_str().unwrap_or("");
        !name.starts_with('.') && (e["dir"] == true || is_sound(name))
    });
    Ok(Json(json!({ "entries": l })))
}

async fn import(
    State(s): State<Arc<App>>,
    UrlPath(server): UrlPath<String>,
    me: User,
    Json(b): Json<Place>,
) -> ApiResult<Json<Value>> {
    need_edit(&s, &me, rights::LIB_IMPORT, None)?;
    let dir = clean_dir(&b.dir)?;
    if !is_sound(&b.name) || b.name.contains(['/', '\\']) {
        return Err(bad(StatusCode::UNSUPPORTED_MEDIA_TYPE, "only sound files"));
    }
    let id = pages::new_id();
    let tmp = s.lib.temp(&id);
    let (s2, to, name) = (s.clone(), tmp.clone(), b.name.clone());
    let got = blocking(move || bring(&s2, &server, &dir, &name, &to)).await?;
    if let Err(e) = got {
        let _ = std::fs::remove_file(&tmp);
        return Err(down(e));
    }
    add_sound(&s, &me, tmp, id, stem(&b.name)).await.map(Json)
}

/// Fait copier un fichier par le Core et attend (deux heures au plus).
fn bring(s: &App, server: &str, dir: &str, name: &str, to: &Path) -> Result<(), String> {
    let app = encode(&s.app_id);
    let r = s.core.post(
        &format!("/api/apps/{app}/reads/{}/get", segment(server)),
        &json!({ "dir": dir, "name": name, "to": to.to_string_lossy() }),
    )?;
    let job = r["id"].as_str().ok_or("the Core refused")?;
    let path = format!("/api/apps/{app}/sends/{}", segment(job));
    let until = std::time::Instant::now() + Duration::from_secs(7200);
    loop {
        let v = s.core.get(&path)?;
        match v["state"].as_str() {
            Some("done") => return Ok(()),
            Some("error") => return Err(v["error"].as_str().unwrap_or("copy failed").into()),
            _ if std::time::Instant::now() > until => return Err("the copy takes too long".into()),
            _ => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_and_folders_only() {
        assert!(is_sound("Virgule.WAV") && is_sound("a.b.mp3"));
        assert!(!is_sound("film.mp4") && !is_sound(".x.wav") && !is_sound("wav"));
        assert_eq!(clean_dir("/a/b/").unwrap(), "a/b");
        assert!(clean_dir("a/../b").is_err() && clean_dir("..").is_err());
    }
}
