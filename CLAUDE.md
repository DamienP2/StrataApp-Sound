# Strata Sound

Cartouchier audio des régies, plugin du Core (contrat : `StrataCore/docs/APPLIS.md`). Rust (axum)
+ React (`web/`, @strata/ui). Textes et commits en français.

## Architecture

- `src/main.rs` : `App` (réglages `settings.json`, régies, `spec`/`spec_after`, `on_air`), routes,
  essais de bout en bout (`tests`).
- `src/mixer.rs` : voix (gain, fondus, LOOP, pause sans clic, clic : arrêter/relancer/pause),
  enchaînement à l'image près, `Played` pour le journal. `src/bus.rs` : un fil par régie (MXL,
  commandes `Cmd`, cartouches prêtes, page choisie, journal).
- `src/pace.rs`, `src/rt.rs` : la cadence du fil d'une régie. Chaque bloc de 10 ms est posé à son
  instant sur l'heure de MXL, 20 ms en avance, à la suite du précédent (`AudioPace`, `write_at` ;
  jamais `write_interleaved`). Un retard ≤ 200 ms est rattrapé d'un coup, au-delà on repart de
  maintenant et le trou est écrit en silence. Le fil passe en `SCHED_FIFO` à `STRATA_RT_PRIORITY`
  si le Core le permet. Compteurs dans l'état de la régie (`late`, `holes`, `realtime`), montrés
  sous LUFS / dBTP quand ils ne sont pas nuls. Core ≥ 0.5.153 (anneau MXL de 500 ms).
- `src/pages.rs` : pages (identifiants lisibles tirés du nom, migrés une fois ; verrou antenne),
  cartouches (`end` stop/loop, `then` : '' / `next` / id, `click`).
- `src/api.rs` : API de l'interface (`/api/ui/pages…`, `/api/rooms/…`, `/api/journal`, WS
  `/api/live`). `src/control.rs` : API d'automatisation (`/api/carts/…`, clé). `src/osc.rs` : OSC.
  `src/journal.rs` : journal de diffusion. `src/strata.rs` : `/strata/settings` (Régies, Sortie,
  API, OSC).
- `web/src` : `App.tsx` (poste, SoloBar, onglets), `Grid.tsx`, `CartDialog.tsx`, `Side.tsx`,
  `Journal.tsx`, `phones.ts` (casque, navigateur seulement).

## Postes et antenne

`x-strata-station*` (src/user.rs). Un droit par geste (`src/rights.rs`, la fiche). Antenne (`need_air`) : le droit du geste, poste qui a l'antenne de
la régie, et la main (`src/hands.rs`, un poste par régie, 409 sinon). Préparer (`need_edit`,
`need_page`, `need_room`) : le droit du geste et poste qui prépare la régie. Clé API et OSC : soumis
ni aux postes ni à la main.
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
