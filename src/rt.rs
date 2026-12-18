//! Le temps réel des fils de cadence (`docs/APPLIS.md` du Core, « La priorité des applis ») :
//! `SCHED_FIFO` à la priorité que le Core permet (`STRATA_RT_PRIORITY`).
//!
//! Seulement pour un fil qui attend entre deux images ou deux blocs de son et fait peu
//! entre-temps. Sans la variable (lancé à la main) ou sans le droit (`EPERM`) : le fil reste tel
//! quel, dit une fois.
use std::sync::atomic::{AtomicBool, Ordering};

/// La priorité permise par le Core ; None : pas donnée, ou coupée (`STRATA_NO_REALTIME`).
pub fn priority() -> Option<i32> {
    if std::env::var("STRATA_NO_REALTIME").is_ok_and(|v| !v.is_empty() && v != "0") {
        return None;
    }
    parse(&std::env::var("STRATA_RT_PRIORITY").ok()?)
}

fn parse(v: &str) -> Option<i32> {
    v.trim()
        .parse::<i32>()
        .ok()
        .filter(|p| (1..=99).contains(p))
}

/// Passe le fil appelant en `SCHED_FIFO` ; vrai s'il y est. Les fils et les programmes qu'il
/// lance ensuite n'en héritent pas (`SCHED_RESET_ON_FORK`).
pub fn realtime(what: &str) -> bool {
    static SAID: AtomicBool = AtomicBool::new(false);
    let Some(p) = priority() else { return false };
    let param = libc::sched_param { sched_priority: p };
    // SAFETY : appel système sur le fil appelant (0 : lui-même), argument initialisé.
    let ok = unsafe {
        libc::sched_setscheduler(0, libc::SCHED_FIFO | libc::SCHED_RESET_ON_FORK, &param)
    } == 0;
    if ok {
        tracing::debug!("{what}: real-time priority {p}");
    } else if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "real-time priority {p} not permitted ({}): the pacing threads keep the normal priority",
            std::io::Error::last_os_error()
        );
    }
    ok
}

/// L'horloge monotone du système, en ns.
pub fn mono_ns() -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY : `ts` est rempli par clock_gettime.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_priority_is_the_one_the_core_gives() {
        assert_eq!(parse("5"), Some(5));
        assert_eq!(parse(" 10\n"), Some(10));
        assert_eq!(parse("0"), None);
        assert_eq!(parse("100"), None);
        assert_eq!(parse("high"), None);
    }
}
