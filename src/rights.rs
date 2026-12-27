//! Les droits de Sound (`[[rights]]` de la fiche), donnés groupe par groupe dans le Core : un par
//! geste, vérifiés dans `api.rs` et `files.rs`.
pub const PLAY: &str = "sound.play";
pub const STOPALL: &str = "sound.stopall";
pub const LEVEL: &str = "sound.level";
pub const CARTS: &str = "sound.carts";
pub const PAGES: &str = "sound.pages";
pub const PAGES_DELETE: &str = "sound.pages.delete";
pub const LOCK: &str = "sound.lock";
pub const GROUPS: &str = "sound.groups";
pub const LIB_IMPORT: &str = "sound.lib.import";
pub const LIB_RENAME: &str = "sound.lib.rename";
pub const LIB_DELETE: &str = "sound.lib.delete";
pub const JOURNAL: &str = "sound.journal";

/// Tous (le droit d'ouvrir Sound, `sound.access`, est vérifié par le Core).
pub const ALL: [&str; 12] = [
    PLAY,
    STOPALL,
    LEVEL,
    CARTS,
    PAGES,
    PAGES_DELETE,
    LOCK,
    GROUPS,
    LIB_IMPORT,
    LIB_RENAME,
    LIB_DELETE,
    JOURNAL,
];

#[test]
fn the_ones_of_the_manifest() {
    let ids: Vec<&str> = include_str!("../strata-app.toml")
        .split("[[rights]]")
        .skip(1)
        .filter_map(|b| b.split("id = \"").nth(1)?.split('"').next())
        .filter(|id| *id != "sound.access")
        .collect();
    assert_eq!(ids, ALL);
}
