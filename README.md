# Strata Sound

Le cartouchier audio des régies d'un serveur Strata : jingles, beds, bruitages, lancés d'un clic
ou d'une touche, mixés par le serveur et envoyés vers une sortie du Core (ST 2110-30, AES67, SDI,
NDI, flux réseau), régie par régie.

- **Cartouchier** : les pages de cartouches à gauche (leur nombre, un point rouge quand une des
  leurs joue), la grille au centre (6 × 4, 8 × 5 ou 4 × 3), la lecture et la sortie de la régie à
  droite. Chaque cartouche montre sa couleur, sa touche, son nom, sa forme d'onde, sa durée (le
  compte à rebours pendant la lecture, l'avancée en aplat de sa couleur), ON ou PRÊT (la suivante
  d'une cartouche « Suivante »), et ses icônes : boucle, fondu, suivante. Un clic la lance, un
  autre l'arrête (avec son fondu de sortie). **Modifier** : un clic la règle, on la glisse sur une
  autre case (échange). Clic droit : Régler, Retirer. Une case vide : « + ».
- **Réglage d'une cartouche** : le fichier, le début et la fin (poignées sur la forme d'onde), les
  fondus d'entrée et de sortie, le niveau, ce qui se passe à la fin (Stop, Boucle, Suivante : la
  prochaine cartouche de la page part à l'échantillon près), la touche, la couleur ; l'écoute dans
  le navigateur.
- **Bibliothèque** : les sons importés, à la place des pages, à glisser sur une cartouche (une case
  vide en fait une nouvelle, une cartouche change de son). Importer (ou glisser des fichiers sur la
  liste ou sur une case) : tout ce que lit ffmpeg (WAV, MP3, AAC, FLAC, AIFF, Ogg…), transcodé en
  WAV stéréo 48 kHz. Clic droit : Renommer, Supprimer ; ▸ écoute dans le navigateur.
- **En lecture** : chaque cartouche qui joue (son compte à rebours, rouge dans les 10 dernières
  secondes), sa forme d'onde, la boucle (coupée : elle finit ce tour), le fondu (le sien, sinon
  2 s), son fader, stop.
- **Sortie** : la destination de la régie (celles de la régie dans Production › Régies, sinon
  toutes celles permises), **Superposer** ou **Une à la fois** (une cartouche lancée arrête les
  autres avec leur fondu), les vumètres L / R (crête, tenue 2 s), la sonie à court terme (LUFS,
  BS.1770, 3 s) et la crête vraie (dBTP, ×4), le master. **Fondu tout**, **Stop tout**.
- **Temps réel** : tous les écrans voient l'état de chaque régie et les pages (WebSocket
  `/api/live`).

## Clavier

Chaque cartouche a sa touche (`F1`…`F12`, `0`…`9`, `A`…`Z`), donnée à la création (la première
libre de la page) et réglable ; la touche lance (ou arrête) la cartouche de la page montrée. Les
chiffres se lisent aussi sur la rangée du haut d'un clavier AZERTY et sur le pavé numérique.

## Postes de travail

Lancer, arrêter, fondre, les faders, le master, la lecture et la sortie d'une régie ne partent que
d'un poste de travail de cette régie (déclaré dans Core › Régies, `X-Strata-Station-Rooms`), avec
le droit *Lancer les cartouches*. Ailleurs on prépare (pages, cartouches, bibliothèque) avec le
droit *Modifier les pages et la bibliothèque*.

## Le mixage

Un fil par régie : les cartouches qui jouent sont sommées en stéréo 48 kHz (float), par blocs de
10 ms écrits 20 ms en avance dans le flux MXL de la régie (`sound/<régie>/audio`) ; le Core
l'envoie vers la sortie choisie (`sound/<régie>` donné à la destination : son image est noire,
son son est celui de la régie). Fondus linéaires, faders et master lissés sur le bloc, rien
au-delà de 0 dBFS.

## Réglages (dans le Core)

- *Production › Régies* : les sorties de Sound de chaque régie. Sans régie, une seule, « Régie ».
- *Réglages › Sound › Accès* : les sorties que Sound peut utiliser ; les droits.
- *Réglages › Sound › Stockage* : le dossier des sons.

## Le plugin dans le Core

- Identifiant `sound`, port 8106, release `sound-<version>-linux-x86_64.tar.gz`.
- ffmpeg du système (ou `STRATA_FFMPEG`) pour l'import.
- Les sons dans `STRATA_STORAGE_SOUNDS` ; les pages (`pages.json`), la bibliothèque
  (`sounds.json`) et la sortie de chaque régie (`buses.json`) dans `STRATA_APP_DATA`.

## Développer

```
cd web && npm install && npm run build && cd ..
STRATA_SOUND_DEV=1 STRATA_APP_DATA=./data cargo run
```

Puis http://127.0.0.1:8106 (ou `npm run dev` dans `web/`, avec `SOUND=http://127.0.0.1:8106`).

## Publier

Actions › Release › Run workflow avec la version (ex. `0.1.0`), ou une étiquette `v0.1.0`.
