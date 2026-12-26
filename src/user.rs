//! Qui fait la requête : le Core l'a vérifié et le dit par ses en-têtes (`X-Strata-*`) ; Sound
//! n'a ni page de connexion ni comptes. Sans ces en-têtes (Sound lancé à part, en développement
//! avec `STRATA_SOUND_DEV=1`), un administrateur local.
use axum::{extract::FromRequestParts, http::request::Parts, http::StatusCode};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct User {
    pub id: String,
    /// Le nom d'utilisateur.
    pub name: String,
    /// Le nom affiché.
    pub display: String,
    /// Administrateur des serveurs.
    pub admin: bool,
    pub groups: Vec<String>,
    pub lang: String,
    pub theme: String,
    /// Ses droits dans Sound, donnés par le Core (`X-Strata-Rights`) ; None : un Core qui ne les
    /// dit pas (aucun droit propre alors).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rights: Option<Vec<String>>,
    /// Le poste de travail d'où vient la requête (Core › Postes), s'il en est un.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub station: Option<Station>,
}

/// Un poste de travail et ses accès (`X-Strata-Station*`).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Station {
    pub id: String,
    pub name: String,
    /// Sa régie (vide : aucune).
    pub room: String,
    /// Les régies où il a accès (un Core d'avant 0.5.210, qui ne dit pas `inputs` et `outputs`).
    pub rooms: Vec<String>,
    /// Les entrées qu'il peut prendre et les canaux qu'il peut commander (Core › Postes) ; `*` :
    /// tout. None : un Core d'avant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<Vec<String>>,
    /// Les canaux qu'il peut préparer (`-prep-outputs`) ; None : tous.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prep: Option<Vec<String>>,
    /// Tout (Sound lancé seul, en développement).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
}

impl Station {
    pub fn from_headers(h: &axum::http::HeaderMap) -> Option<Station> {
        let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
        let id = get("x-strata-station").filter(|v| !v.trim().is_empty())?;
        let list = |k: &str| -> Option<Vec<String>> {
            Some(
                get(k)?
                    .split(',')
                    .map(|r| decode(r.trim()))
                    .filter(|r| !r.is_empty())
                    .collect(),
            )
        };
        Some(Station {
            id,
            name: decode(&get("x-strata-station-name").unwrap_or_default()),
            room: decode(&get("x-strata-station-room").unwrap_or_default()),
            rooms: list("x-strata-station-rooms").unwrap_or_default(),
            inputs: list("x-strata-station-inputs"),
            outputs: list("x-strata-station-outputs"),
            prep: list("x-strata-station-prep-outputs"),
            any: false,
        })
    }

    /// Le Core lui donne-t-il cette entrée, ou ce canal ?
    pub fn covers(list: &[String], id: &str) -> bool {
        list.iter().any(|x| x == "*" || x == id)
    }

    /// Peut-il préparer cette régie (None : l'une au moins) ?
    pub fn prepares(&self, room: Option<&str>) -> bool {
        self.prep
            .as_ref()
            .is_none_or(|l| room.map_or(!l.is_empty(), |r| Self::covers(l, r)))
    }

    /// Ce poste est-il dans l'une de ces régies ?
    pub fn in_any(&self, rooms: &[String]) -> bool {
        self.any || rooms.iter().any(|r| self.rooms.contains(r))
    }
}

/// Un en-tête encodé en pourcentage.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

impl User {
    /// Qui annule ce qu'il a fait : la personne, sur ce poste.
    pub fn key(&self) -> String {
        let st = self.station.as_ref().map_or("", |s| s.id.as_str());
        format!("{}/{st}", self.id)
    }

    pub fn from_headers(h: &axum::http::HeaderMap) -> Option<User> {
        let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).map(str::to_string);
        let id = get("x-strata-user-id")?;
        Some(User {
            id,
            name: decode(&get("x-strata-user").unwrap_or_default()),
            display: decode(&get("x-strata-user-name").unwrap_or_default()),
            admin: get("x-strata-admin").as_deref() == Some("1"),
            groups: get("x-strata-groups")
                .unwrap_or_default()
                .split(',')
                .filter(|g| !g.is_empty())
                .map(str::to_string)
                .collect(),
            lang: get("x-strata-lang").unwrap_or_default(),
            theme: get("x-strata-theme").unwrap_or_default(),
            rights: get("x-strata-rights").map(|v| {
                v.split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(str::to_string)
                    .collect()
            }),
            station: Station::from_headers(h),
        })
    }

    /// En développement : un administrateur local, sur un poste de toutes les régies (ou celui
    /// que disent les en-têtes, pour essayer).
    fn dev(h: &axum::http::HeaderMap) -> User {
        User {
            id: "dev".into(),
            name: "dev".into(),
            display: "Développement".into(),
            admin: true,
            station: Some(Station::from_headers(h).unwrap_or(Station {
                id: "dev".into(),
                name: "Dev".into(),
                any: true,
                ..Station::default()
            })),
            ..User::default()
        }
    }
}

impl<S: Send + Sync> FromRequestParts<S> for User {
    type Rejection = (StatusCode, String);

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        if let Some(u) = User::from_headers(&parts.headers) {
            return Ok(u);
        }
        if std::env::var("STRATA_SOUND_DEV").is_ok_and(|v| v == "1") {
            return Ok(User::dev(&parts.headers));
        }
        Err((
            StatusCode::UNAUTHORIZED,
            "open Sound from Strata Core".into(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        let mut h = axum::http::HeaderMap::new();
        assert!(User::from_headers(&h).is_none());
        h.insert("x-strata-user-id", "u1".parse().unwrap());
        h.insert("x-strata-user-name", "Ann%20L%C3%A9vy".parse().unwrap());
        h.insert("x-strata-admin", "1".parse().unwrap());
        h.insert("x-strata-groups", "g1,g2".parse().unwrap());
        let u = User::from_headers(&h).unwrap();
        assert_eq!(
            (u.display.as_str(), u.admin, u.groups.len()),
            ("Ann Lévy", true, 2)
        );
        assert_eq!(decode("100%"), "100%");
        assert!(u.station.is_none());
        h.insert("x-strata-station", "s1".parse().unwrap());
        h.insert("x-strata-station-name", "Poste%201".parse().unwrap());
        h.insert(
            "x-strata-station-rooms",
            "R%C3%A9gie%20A,R%C3%A9gie%20B".parse().unwrap(),
        );
        let st = User::from_headers(&h).unwrap().station.unwrap();
        assert_eq!(st.name, "Poste 1");
        assert_eq!(st.rooms, vec!["Régie A".to_string(), "Régie B".to_string()]);
        assert!(st.in_any(&["Régie B".to_string()]));
        assert!(!st.in_any(&["Régie C".to_string()]));
        assert!(st.inputs.is_none() && st.outputs.is_none());
        h.insert("x-strata-station-inputs", "*".parse().unwrap());
        h.insert("x-strata-station-outputs", "".parse().unwrap());
        let st = User::from_headers(&h).unwrap().station.unwrap();
        assert!(Station::covers(st.inputs.as_ref().unwrap(), "2"));
        assert!(!Station::covers(st.outputs.as_ref().unwrap(), "1"));
        assert!(st.prepares(None) && st.prepares(Some("Régie A")));
        h.insert(
            "x-strata-station-prep-outputs",
            "R%C3%A9gie%20A".parse().unwrap(),
        );
        let st = User::from_headers(&h).unwrap().station.unwrap();
        assert!(st.prepares(None) && st.prepares(Some("Régie A")));
        assert!(!st.prepares(Some("Régie B")));
        h.insert("x-strata-station-prep-outputs", "".parse().unwrap());
        let st = User::from_headers(&h).unwrap().station.unwrap();
        assert!(!st.prepares(None));
    }
}
