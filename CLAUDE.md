# Strata Sound

Cartouchier audio des régies, plugin du Core (contrat : `StrataCore/docs/APPLIS.md`). Rust (axum)
+ React (`web/`, @strata/ui). Textes et commits en français.

## Architecture

- `src/main.rs` : `App` (réglages `settings.json`, régies, `spec`/`spec_after`, `on_air`), routes,
  essais de bout en bout (`tests`).
- `src/mixer.rs` : voix (gain, fondus, LOOP, pause sans clic, clic : arrêter/relancer/pause),
  enchaînement à l'image près, `Played` pour le journal. `src/bus.rs` : un fil par régie (MXL,
  commandes `Cmd`, cartouches prêtes, page choisie, journal).
- `src/pages.rs` : pages (identifiants lisibles tirés du nom, migrés une fois ; verrou antenne),
  cartouches (`end` stop/loop, `then` : '' / `next` / id, `click`).
- `src/api.rs` : API de l'interface (`/api/ui/pages…`, `/api/rooms/…`, `/api/journal`, WS
  `/api/live`). `src/control.rs` : API d'automatisation (`/api/carts/…`, clé). `src/osc.rs` : OSC.
  `src/journal.rs` : journal de diffusion. `src/strata.rs` : `/strata/settings` (Régies, Sortie,
  API, OSC).
- `web/src` : `App.tsx` (poste, SoloBar, onglets), `Grid.tsx`, `CartDialog.tsx`, `Side.tsx`,
  `Journal.tsx`, `phones.ts` (casque, navigateur seulement).

## Postes et antenne

`x-strata-station*` (src/user.rs). Antenne (`need_air`) : droit `sound.play` ET poste d'une régie de
Sound ; hors poste = Préparation (serveur et interface). Clé API et OSC : pas soumis aux postes.
Les chemins de l'API d'automatisation sont `[relay] public` : l'interface ne doit jamais s'en
servir (le Core n'y passe pas l'identité).

## Essais

- `cargo clippy --release --all-targets -- -D warnings`, `cargo test --release`.
- **Pas de `cargo fmt` dans ce dépôt** : style tenu à la main (lignes ≤ 100, comme rustfmt ; la CI
  fait `cargo fmt --check`).
- Web : `cd web && npm run build` (tsc + vite) ; jamais prettier.
- Interface sans Core : `STRATA_SOUND_DEV=1 STRATA_APP_DATA=… STRATA_APP_BIND=127.0.0.1:18406
  STRATA_CORE_URL=http://127.0.0.1:9 target/release/strata-sound`. Sans en-têtes : un
  administrateur sur un poste de toutes les régies. Avec `x-strata-user-id`, `x-strata-rights` et
  sans `x-strata-station` : Préparation (Playwright `extraHTTPHeaders`).
- Release : Actions › Release (`workflow_dispatch`, `inputs[version]`).
