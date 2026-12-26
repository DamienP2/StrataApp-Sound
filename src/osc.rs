//! OSC (UDP) : les commandes de l'API d'automatisation, pour une console, un automate ou des GPI
//! passés par un convertisseur. Fermé par défaut ; ouvert et son port dans *Réglages › Sound ›
//! API*. Sans clé : à n'ouvrir que sur un réseau de régie.
//!
//! - `/carts/{page}/{case}/play|stop|toggle|cue|pause`, `/carts/{page}/{case}/end` (`"loop"` ou
//!   `"stop"`, ou 1 / 0), `/carts/{page}/{case}/fade` (ms, facultatif) ;
//! - `/stop-all`, `/fade-all` (ms, facultatif), `/pages/{id}/select` ;
//! - `/rooms/{régie}/…` devant l'une d'elles choisit la régie (sinon la première).
//!
//! Un message avec un premier argument nombre à 0 est ignoré (le relâchement d'un bouton).
use std::{net::UdpSocket, sync::Arc, time::Duration};

use crate::{
    bus::Cmd,
    control::{self, Act},
    mixer::{End, Who},
    App,
};

/// Un argument d'un message OSC.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Int(i64),
    Float(f64),
    Str(String),
}

impl Arg {
    fn num(&self) -> Option<f64> {
        match self {
            Arg::Int(v) => Some(*v as f64),
            Arg::Float(v) => Some(*v),
            Arg::Str(s) => s.trim().parse().ok(),
        }
    }
}

/// Une chaîne OSC (finie par un zéro, complétée à 4 octets) ; rend la suite.
fn string(b: &[u8]) -> Option<(String, &[u8])> {
    let end = b.iter().position(|x| *x == 0)?;
    let s = std::str::from_utf8(&b[..end]).ok()?.to_string();
    let next = (end + 4) & !3;
    Some((s, b.get(next..).unwrap_or(&[])))
}

fn int(b: &[u8]) -> Option<(u32, &[u8])> {
    let v = u32::from_be_bytes(b.get(..4)?.try_into().ok()?);
    Some((v, &b[4..]))
}

/// Les messages d'un paquet (les paquets groupés, `#bundle`, compris).
pub fn parse(b: &[u8]) -> Vec<(String, Vec<Arg>)> {
    let mut out = Vec::new();
    walk(b, &mut out, 0);
    out
}

fn walk(b: &[u8], out: &mut Vec<(String, Vec<Arg>)>, depth: u8) {
    if depth > 4 {
        return;
    }
    if b.starts_with(b"#bundle\0") {
        let mut rest = b.get(16..).unwrap_or(&[]);
        while let Some((len, r)) = int(rest) {
            let Some(part) = r.get(..len as usize) else {
                return;
            };
            walk(part, out, depth + 1);
            rest = &r[len as usize..];
        }
        return;
    }
    let Some((addr, rest)) = string(b) else {
        return;
    };
    if !addr.starts_with('/') {
        return;
    }
    let mut args = Vec::new();
    if let Some((tags, mut rest)) = string(rest).filter(|(t, _)| t.starts_with(',')) {
        for t in tags[1..].chars() {
            let a = match t {
                'i' => int(rest).map(|(v, r)| (Arg::Int(v as i32 as i64), r)),
                'f' => int(rest).map(|(v, r)| (Arg::Float(f32::from_bits(v) as f64), r)),
                'h' => rest.get(..8).map(|x| {
                    let v = i64::from_be_bytes(x.try_into().unwrap_or([0; 8]));
                    (Arg::Int(v), &rest[8..])
                }),
                'd' => rest.get(..8).map(|x| {
                    let v = f64::from_be_bytes(x.try_into().unwrap_or([0; 8]));
                    (Arg::Float(v), &rest[8..])
                }),
                's' | 'S' => string(rest).map(|(v, r)| (Arg::Str(v), r)),
                'T' => Some((Arg::Int(1), rest)),
                'F' => Some((Arg::Int(0), rest)),
                _ => None,
            };
            let Some((a, r)) = a else {
                break;
            };
            args.push(a);
            rest = r;
        }
    }
    out.push((addr, args));
}

/// Fait ce que dit un message.
pub fn run_message(s: &App, addr: &str, args: &[Arg]) -> Result<(), String> {
    // Un bouton relâché (1 puis 0) : seul l'appui compte.
    if args.first().and_then(Arg::num) == Some(0.0) && !addr.ends_with("/end") {
        return Ok(());
    }
    let mut parts: Vec<&str> = addr.split('/').filter(|p| !p.is_empty()).collect();
    let mut room = "";
    if parts.first() == Some(&"sound") {
        parts.remove(0);
    }
    if parts.len() >= 2 && parts[0] == "rooms" {
        room = parts[1];
        parts.drain(..2);
    }
    let bus = match parts.as_slice() {
        ["carts" | "pages", page, ..] => control::room_for(s, room, page)?,
        _ => control::room_of(s, room)?,
    };
    let who = Who {
        by: "osc".into(),
        ..Who::default()
    };
    let ms = args.first().and_then(Arg::num).map(|v| v.max(0.0) as u64);
    match parts.as_slice() {
        ["carts", page, slot, cmd] => {
            let act = match *cmd {
                "end" => Act::End(match args.first() {
                    Some(Arg::Str(m)) if m == "loop" => End::Loop,
                    Some(Arg::Str(m)) if m == "stop" => End::Stop,
                    Some(a) if a.num().is_some() => {
                        if a.num() == Some(0.0) {
                            End::Stop
                        } else {
                            End::Loop
                        }
                    }
                    _ => return Err("end: loop or stop".into()),
                }),
                "fade" => Act::Fade(ms),
                c => Act::parse(c, "", None)?,
            };
            control::run_cart(s, &bus, page, slot, act, who)
        }
        ["stop-all"] => {
            bus.send(Cmd::StopAll);
            Ok(())
        }
        ["fade-all"] => {
            bus.send(Cmd::FadeAll(ms));
            Ok(())
        }
        ["pages", page, "select"] => control::select_page(s, &bus, page),
        _ => Err("unknown address".into()),
    }
}

/// Le fil OSC : ouvert, fermé ou changé de port quand les réglages changent.
pub fn run(app: Arc<App>) {
    let mut sock: Option<(u16, UdpSocket)> = None;
    let mut buf = vec![0u8; 65_536];
    loop {
        let set = app.settings();
        let want = set.osc.then_some(set.osc_port);
        if sock.as_ref().map(|x| x.0) != want {
            sock = None;
            if let Some(port) = want {
                match UdpSocket::bind(("0.0.0.0", port)) {
                    Ok(u) => {
                        let _ = u.set_read_timeout(Some(Duration::from_secs(1)));
                        tracing::info!("OSC on UDP {port}");
                        sock = Some((port, u));
                    }
                    Err(e) => {
                        tracing::warn!("OSC: cannot listen on UDP {port}: {e}");
                        std::thread::sleep(Duration::from_secs(5));
                        continue;
                    }
                }
            }
        }
        let Some((_, u)) = &sock else {
            std::thread::sleep(Duration::from_secs(1));
            continue;
        };
        let Ok((n, from)) = u.recv_from(&mut buf) else {
            continue;
        };
        for (addr, args) in parse(&buf[..n]) {
            match run_message(&app, &addr, &args) {
                Ok(()) => tracing::debug!("OSC {addr} from {from}"),
                Err(e) => tracing::warn!("OSC {addr} from {from}: {e}"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pad(s: &str) -> Vec<u8> {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        b
    }

    #[test]
    fn parses() {
        let mut m = pad("/carts/beds/3/fade");
        m.extend(pad(",if"));
        m.extend(1500i32.to_be_bytes());
        m.extend(0.5f32.to_bits().to_be_bytes());
        assert_eq!(
            parse(&m),
            vec![(
                "/carts/beds/3/fade".to_string(),
                vec![Arg::Int(1500), Arg::Float(0.5)]
            )]
        );
        let mut b = pad("#bundle");
        b.extend([0u8; 8]);
        let one = pad("/stop-all");
        b.extend((one.len() as u32).to_be_bytes());
        b.extend(&one);
        let mut two = pad("/carts/1/F1/end");
        two.extend(pad(",s"));
        two.extend(pad("loop"));
        b.extend((two.len() as u32).to_be_bytes());
        b.extend(&two);
        let l = parse(&b);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0], ("/stop-all".to_string(), vec![]));
        assert_eq!(l[1].1, vec![Arg::Str("loop".into())]);
        assert!(parse(b"garbage").is_empty());
        assert!(parse(&[]).is_empty());
    }
}
