//! La main : quel poste commande chaque régie. Un seul à la fois ; une régie libre est prise par la
//! première commande d'antenne, un autre poste doit « Prendre la main ». En mémoire seulement ;
//! l'automatisation (API, OSC, enchaînements) n'y est pas soumise.
use crate::user::User;
use serde::Serialize;
use std::{collections::BTreeMap, sync::Mutex};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Hand {
    /// Le poste ; sur un ordinateur non déclaré, la personne.
    pub id: String,
    pub name: String,
}

impl Hand {
    /// Le poste d'où vient cette personne ; None : Sound lancé seul, ou un Core qui n'en dit pas.
    pub fn of(u: &User) -> Option<Hand> {
        let st = u.station.as_ref().filter(|s| !s.any)?;
        Some(if st.id == "open" {
            Hand {
                id: format!("open:{}", u.id),
                name: if u.display.is_empty() {
                    u.name.clone()
                } else {
                    u.display.clone()
                },
            }
        } else {
            Hand {
                id: st.id.clone(),
                name: st.name.clone(),
            }
        })
    }
}

#[derive(Default)]
pub struct Hands(Mutex<BTreeMap<String, Hand>>);

impl Hands {
    /// Une commande d'antenne : la régie est à ce poste, ou le devient si elle est libre. Sinon,
    /// qui la tient.
    pub fn claim(&self, room: &str, who: Option<Hand>) -> Result<(), Hand> {
        let Some(who) = who else { return Ok(()) };
        let mut l = self.0.lock().unwrap();
        match l.get(room) {
            Some(h) if h.id != who.id => Err(h.clone()),
            _ => {
                l.insert(room.to_string(), who);
                Ok(())
            }
        }
    }

    /// Prend la main, quel que soit celui qui la tient ; rend celui qui la perd.
    pub fn take(&self, room: &str, who: Hand) -> Option<Hand> {
        let id = who.id.clone();
        self.0
            .lock()
            .unwrap()
            .insert(room.to_string(), who)
            .filter(|h| h.id != id)
    }

    pub fn list(&self) -> BTreeMap<String, Hand> {
        self.0.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user::Station;

    fn at(id: &str, name: &str, user: &str) -> User {
        User {
            id: user.into(),
            display: user.to_uppercase(),
            station: Some(Station {
                id: id.into(),
                name: name.into(),
                ..Station::default()
            }),
            ..User::default()
        }
    }

    #[test]
    fn one_station_at_a_time() {
        let h = Hands::default();
        let (a, b) = (at("1", "Son", "ann"), at("2", "Plateau", "bob"));
        assert!(h.claim("A", Hand::of(&a)).is_ok() && h.claim("A", Hand::of(&a)).is_ok());
        assert_eq!(h.claim("A", Hand::of(&b)).unwrap_err().name, "Son");
        // Une autre régie est libre ; sans poste (Sound seul), rien n'est tenu.
        assert!(h.claim("B", Hand::of(&b)).is_ok() && h.claim("A", None).is_ok());
        let lost = h.take("A", Hand::of(&b).unwrap());
        assert_eq!(lost.map(|x| x.name), Some("Son".into()));
        assert!(h.take("A", Hand::of(&b).unwrap()).is_none());
        assert!(h.claim("A", Hand::of(&a)).is_err());
        // Un ordinateur non déclaré : chaque personne compte pour un poste.
        let (x, y) = (at("open", "", "ann"), at("open", "", "bob"));
        assert!(h.claim("C", Hand::of(&x)).is_ok());
        assert_eq!(h.claim("C", Hand::of(&y)).unwrap_err().name, "ANN");
        assert_eq!(h.list().len(), 3);
    }
}
