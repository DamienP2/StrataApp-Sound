//! Ce que Sound demande au Core, sur la machine (`STRATA_CORE_URL`) : le matériel partagé (le
//! domaine MXL, le fuseau ; `/api/hardware/shared`), ses destinations
//! (`/api/apps/<id>/destinations`) et ses dossiers (`/api/apps/<id>/runtime`). Les réponses sont
//! gardées un instant : plusieurs écrans ouverts ne multiplient pas les appels.
use serde_json::Value;
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Cached<T> = Option<(Instant, Arc<T>)>;

/// L'en-tête qui nomme l'appli auprès du Core.
const APP_HEADER: &str = "X-Strata-App";

/// L'identifiant du plugin (`STRATA_APP_ID`, donné par le Core).
fn app_id() -> &'static str {
    static ID: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ID.get_or_init(|| std::env::var("STRATA_APP_ID").unwrap_or_else(|_| "sound".into()))
}

#[derive(Default)]
struct Cache {
    shared: Cached<Value>,
    runtime: Cached<Value>,
    dests: Cached<Vec<Value>>,
}

pub struct Core {
    base: String,
    agent: ureq::Agent,
    cache: Mutex<Cache>,
}

impl Core {
    pub fn new(base: &str) -> Core {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .build()
            .into();
        Core {
            base: base.trim_end_matches('/').to_string(),
            agent,
            cache: Mutex::new(Cache::default()),
        }
    }

    pub fn get(&self, path: &str) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let mut res = self
            .agent
            .get(&url)
            .header(APP_HEADER, app_id())
            .call()
            .map_err(|e| format!("Core {path}: {e}"))?;
        res.body_mut()
            .read_json::<Value>()
            .map_err(|e| format!("Core {path}: {e}"))
    }

    pub fn post(&self, path: &str, body: &Value) -> Result<Value, String> {
        let url = format!("{}{path}", self.base);
        let mut res = self
            .agent
            .post(&url)
            .header(APP_HEADER, app_id())
            .send_json(body)
            .map_err(|e| format!("Core {path}: {e}"))?;
        Ok(res.body_mut().read_json::<Value>().unwrap_or(Value::Null))
    }

    /// Une attente longue (`secs` au plus).
    pub fn long_get(&self, path: &str, secs: u64) -> Result<Value, String> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(secs)))
            .build()
            .into();
        let mut res = agent
            .get(&format!("{}{path}", self.base))
            .header(APP_HEADER, app_id())
            .call()
            .map_err(|e| format!("Core {path}: {e}"))?;
        res.body_mut()
            .with_config()
            .limit(64 << 20)
            .read_json::<Value>()
            .map_err(|e| format!("Core {path}: {e}"))
    }

    /// Ce que le Core règle pour Sound (gardé 10 s) : ses dossiers, leurs limites.
    pub fn runtime(&self) -> Result<Arc<Value>, String> {
        if let Some((t, v)) = &self.cache.lock().unwrap().runtime {
            if t.elapsed() < Duration::from_secs(10) {
                return Ok(v.clone());
            }
        }
        let v = Arc::new(self.get(&format!("/api/apps/{}/runtime", encode(app_id())))?);
        self.cache.lock().unwrap().runtime = Some((Instant::now(), v.clone()));
        Ok(v)
    }

    /// Oublie ce qui est gardé (le Core a changé les réglages de Sound).
    pub fn forget(&self) {
        let mut c = self.cache.lock().unwrap();
        c.runtime = None;
        c.dests = None;
    }

    /// Les destinations que Sound peut utiliser (gardées 2 s).
    pub fn destinations(&self) -> Result<Arc<Vec<Value>>, String> {
        if let Some((t, v)) = &self.cache.lock().unwrap().dests {
            if t.elapsed() < Duration::from_secs(2) {
                return Ok(v.clone());
            }
        }
        let v = self.get(&format!("/api/apps/{}/destinations", encode(app_id())))?;
        let v = Arc::new(v["destinations"].as_array().cloned().unwrap_or_default());
        self.cache.lock().unwrap().dests = Some((Instant::now(), v.clone()));
        Ok(v)
    }

    /// Envoie un flux MXL de Sound vers une destination (qui lui est alors réservée).
    pub fn start_destination(&self, dest: &str, flow: &str) -> Result<(), String> {
        let path = format!(
            "/api/apps/{}/destinations/{}/start",
            encode(app_id()),
            segment(dest)
        );
        self.cache.lock().unwrap().dests = None;
        self.post(&path, &serde_json::json!({ "source": flow }))
            .map(|_| ())
    }

    /// Rend une destination.
    pub fn stop_destination(&self, dest: &str) -> Result<(), String> {
        let path = format!(
            "/api/apps/{}/destinations/{}/stop",
            encode(app_id()),
            segment(dest)
        );
        self.cache.lock().unwrap().dests = None;
        self.post(&path, &serde_json::json!({})).map(|_| ())
    }

    /// Le matériel partagé du serveur (gardé 5 s).
    pub fn shared(&self) -> Result<Arc<Value>, String> {
        if let Some((t, v)) = &self.cache.lock().unwrap().shared {
            if t.elapsed() < Duration::from_secs(5) {
                return Ok(v.clone());
            }
        }
        let v = Arc::new(self.get("/api/hardware/shared")?);
        self.cache.lock().unwrap().shared = Some((Instant::now(), v.clone()));
        Ok(v)
    }
}

/// Un morceau de chemin (`/` compris encodé).
pub fn segment(s: &str) -> String {
    encode(s).replace('/', "%2F")
}

/// Encodage en pourcentage d'un paramètre d'adresse.
pub fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(encode("2110in/retour"), "2110in/retour");
        assert_eq!(segment("sdi:c1/2"), "sdi:c1%2F2".replace(':', "%3A"));
    }
}
