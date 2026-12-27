# Strata Sound

Le cartouchier audio des régies d'un serveur Strata : jingles, beds, bruitages, lancés d'un clic
ou d'une touche, mixés par le serveur et envoyés vers une sortie du Core (ST 2110-30, AES67, SDI,
NDI, flux réseau), régie par régie.

- **Cartouchier** : les pages en onglets (leur nombre de cartouches, un point rouge quand une des
  leurs joue, un cadenas sous le verrou antenne), la grille au centre (6 × 4, 8 × 5 ou 4 × 3), la
  lecture et la sortie de la régie à droite. Chaque cartouche montre sa couleur, sa touche, son
  nom, sa forme d'onde, sa durée (le compte à rebours pendant la lecture, l'avancée en aplat de sa
  couleur), ON, PAUSE ou PRÊT (celle qui part à la fin d'une autre, ou dite prête par l'API), le
  casque, et la **boucle** (allumée : LOOP ; éteinte : STOP) : sa fin, choisie sans la lancer et gardée avec elle. Un clic la
  lance ; pendant sa lecture, un clic l'arrête (avec son fondu de sortie), la relance ou la met en
  pause, selon son réglage. **Modifier** : la liste des sons s'ouvre à gauche et la taille de la
  grille se choisit ; un clic règle la cartouche, on la glisse sur une autre case (échange) ou sur
  un autre onglet (la première case libre ; tenue dessus, la page s'ouvre pour choisir la case). Clic droit : Régler, Retirer. Une case vide : « + ».
- **Casque** : le bouton casque d'une cartouche l'écoute sur ce poste seulement (le son sort par
  le navigateur, jamais vers l'antenne), une à la fois ; en haut, la cartouche écoutée, le volume
  du casque et CLEAR SOLO.
- **Verrou antenne** (le cadenas d'une page) : ses cartouches ne se modifient plus (ni réglage, ni
  déplacement, ni retrait, ni la page elle-même) ; elles se lancent toujours, LOOP / STOP compris.
- **Réglage d'une cartouche** : le fichier, le début et la fin (poignées sur la forme d'onde), les
  fondus d'entrée et de sortie (ms), le gain (dB ; **Auto** : ramené à −23 LUFS, sans dépasser
  −1 dBFS en crête), ce que fait un clic pendant la lecture
  (Arrêter, Relancer, Pause), la fin (STOP, LOOP), la cartouche lancée à sa fin (la suivante de la
  page, ou n'importe laquelle : elle part à l'échantillon près), la touche, la couleur ; l'écoute
  dans le navigateur.
- **Glisser-déposer** : un son de la liste, ou des fichiers du poste, sur une case (un fichier par
  case libre à partir d'elle, numérotées d'avance) ou sur un onglet ; l'import avance dans la case.
  Une cartouche déjà là change de son et garde ses réglages.
- **Bibliothèque** : tous les sons importés, leur durée, leur sonie intégrée (LUFS, BS.1770-4),
  les pages où ils servent ; écouter, renommer, supprimer (jamais un son d'une page verrouillée ;
  sinon la question dit quelles cartouches n'auront plus de son), Utilisés / Non utilisés. Importer (ou y
  glisser des fichiers) : tout ce que lit ffmpeg (WAV, MP3, AAC, FLAC, AIFF, Ogg…), transcodé en
  WAV stéréo 48 kHz.
- **En lecture** : chaque cartouche qui joue (son compte à rebours, rouge dans les 10 dernières
  secondes), sa forme d'onde, la boucle (coupée : elle finit ce tour), le fondu (le sien, sinon
  2 s), pause, son fader, stop.
- **Sortie** : **Superposer** ou **Une à la fois** (une cartouche lancée arrête les autres avec
  leur fondu), les vumètres L / R (crête, tenue 2 s), la sonie à court terme (LUFS, BS.1770, 3 s)
  et la crête vraie (dBTP, ×4), le master. **Fondu tout**, **Stop tout**. La destination se règle
  dans le Core.
- **Journal** : ce qui est passé à l'antenne (l'heure, la cartouche, sa page, ce qu'elle a joué,
  la régie, le poste, la personne, ou API, OSC, enchaînement), sur un jour, 7 ou 30 jours ;
  **CSV**. Gardé 90 jours (`journal.jsonl`).
- **Temps réel** : tous les écrans voient l'état de chaque régie et les pages (WebSocket
  `/api/live`).

- **Groupes** (en mode Modifier, communs à toutes les régies ; `groups.json`) : une cartouche peut
  être d'un groupe. **Une à la fois** : une cartouche lancée arrête celles de son groupe, avec leur
  fondu. **Ducking** : le groupe baisse (200 ms) pendant qu'une cartouche hors du groupe joue, puis
  remonte (800 ms) ; en pause ou en train de s'arrêter, elle ne compte plus. Deux groupes qui ont
  un ducking ne se baissent pas l'un l'autre.
- **Dupliquer** (clic droit) : une page (à côté d'elle, sans son verrou), une cartouche (dans la
  première case libre, avec une touche libre).
- **Exporter / importer une page** : un fichier `.strata-page` (un tar : `page.json`, puis les sons
  en WAV) avec la page, ses groupes et ses sons. Un son déjà dans la bibliothèque (le même, à
  l'échantillon près) n'est pas ajouté ; un groupe du même nom est repris.
- **Importer** : des serveurs de fichiers du Core permis à Sound (*Réglages › Sound › Fichiers*), ou
  de ce poste ; le son est copié dans la bibliothèque. Sans serveur permis, l'explorateur du poste.
- **Loupe** : la forme d'onde d'une cartouche se rapproche à la molette, début et fin au centième.
- **Pages par régie** : une page est à une régie (elle ne se montre et ne se lance que là), ou à
  toutes. En préparation, on voit celles de chaque régie. La page d'une régie qui n'existe plus est
  à toutes.
- **Annuler / Rétablir** (Ctrl+Z, Ctrl+Maj+Z, en mode Modifier) : les pages et les cartouches
  créées, réglées, déplacées ou retirées, 100 pas par personne et par poste, jusqu'au redémarrage
  de Sound. Ce que quelqu'un d'autre a changé depuis n'est pas touché. Pas les groupes, ni les sons.

## Clavier

Chaque cartouche a sa touche (`F1`…`F12`, `0`…`9`, `A`…`Z`), donnée à la création (la première
libre de la page) et réglable ; la touche lance (ou arrête) la cartouche de la page montrée. Les
chiffres se lisent aussi sur la rangée du haut d'un clavier AZERTY et sur le pavé numérique.

## Postes de travail

La régie ouverte est celle du poste, sinon la première où il a l'antenne, sinon la première qu'il
prépare ; ouvrir la page d'une autre de ses régies y passe. Le Core donne, poste par poste
(*Exploitation › Postes*), deux droits par régie :

- **Antenne** (`X-Strata-Station-Outputs`, avec les droits de la rubrique *Antenne*) : lancer, arrêter,
  fondre, mettre en pause, les faders ; tout couper ; le master et la lecture ;
- **Préparation** (`X-Strata-Station-Prep-Outputs`, avec ceux des rubriques *Pages* et *Bibliothèque*) :
  les pages de la régie et leurs cartouches. Les pages de toutes les régies, la bibliothèque et les
  groupes : préparer une régie au moins.

Une régie sans l'un ni l'autre ne se montre pas ; en préparation seule, on écoute au casque et rien
ne part à l'antenne. Le serveur refuse le reste.

**La main** : un seul poste commande une régie à la fois. Elle va au premier qui lance quelque
chose ; son nom se montre en haut, sur tous les postes. Un autre poste clique *Prendre la main* :
rien ne change à l'antenne. Elle s'oublie au redémarrage de Sound. L'API et OSC ne sont soumis ni aux
postes ni à la main.

## API d'automatisation

Pour Bitfocus Companion, un Stream Deck ou un automate, sans session : chaque appel porte la clé de
*Réglages › Sound › API* (`Authorization: Bearer <clé>`, ou `?key=<clé>`). `{page}` : son
identifiant (`journal-20h`, tiré de son nom à sa création), son numéro ou son nom ; `{case}` : son
numéro (1 : en haut à gauche), sa touche (`F1`) ou l'identifiant de la cartouche. `?room=<régie>`
choisit la régie, sinon celle de la page, sinon la première ; la page d'une autre régie est
refusée. POST (ou GET) :

- `/api/carts/{page}/{case}/play` (ou reprise), `stop`, `toggle` (un clic), `cue` (PRÊT), `pause`
  (ou reprise), `end?mode=loop|stop`, `fade?ms=2000` ;
- `/api/stop-all`, `/api/fade-all?ms=2000`, `/api/pages/{page}/select` (la page montrée sur les
  écrans de la régie) ;
- `GET /api/state`, `GET /api/pages`, `GET /api/events` (WebSocket : l'état à chaque changement).

**OSC** (UDP, fermé par défaut ; ouvert et son port dans *Réglages › Sound › API*, sans clé) : les
mêmes commandes, `/carts/{page}/{case}/play`, `…/end "loop"`, `…/fade 2000`, `/stop-all`,
`/fade-all`, `/pages/{page}/select`, `/rooms/{régie}/…` pour une autre régie. Un premier argument
à 0 est ignoré (bouton relâché). C'est aussi l'entrée des GPI, par un boîtier GPI vers OSC ou HTTP.

## Le mixage

Un fil par régie : les cartouches qui jouent sont sommées en stéréo 48 kHz (float), par blocs de
10 ms écrits 20 ms en avance dans le flux MXL de la régie (`sound/<régie>/audio`) ; le Core
l'envoie vers les sorties de la régie (`sound/<régie>` donné à la destination : son image est noire,
son son est celui de la régie). Fondus linéaires, faders et master lissés sur le bloc.
Un limiteur garde la sortie sous −1 dBTP quand plusieurs cartouches s'ajoutent (il voit la crête
2 ms avant, le gain remonte en 100 ms) ; en dessous, le son passe tel quel.

## Réglages (dans le Core)

- *Exploitation › Postes* : les régies, les postes et leurs accès. Sans régie, une seule, « Régie ».
- *Réglages › Sound › Sorties* : les sorties du son de chaque régie (un canal par régie,
  `/strata/outputs`). Celle qu'une régie avait avant est reprise par le Core.
- *Réglages › Sound › API* : la clé, les adresses à copier, OSC.
- *Réglages › Sound › Droits* (ou *Accès › Groupes*) : un droit par geste, groupe par groupe
  (`src/rights.rs`). Annuler et rétablir : ce qu'on a changé soi-même.
- *Réglages › Sound › Stockage* : le dossier des sons.

## Le plugin dans le Core

- Identifiant `sound`, port 8106, release `sound-<version>-linux-x86_64.tar.gz`.
- ffmpeg du système (ou `STRATA_FFMPEG`) pour l'import.
- Les sons dans `STRATA_STORAGE_SOUNDS` ; les pages (`pages.json`), la bibliothèque
  (`sounds.json`), la sortie de chaque régie (`buses.json`), les réglages (`settings.json`) et le
  journal (`journal.jsonl`) dans `STRATA_APP_DATA`.
- `[relay] public` : les adresses de l'API d'automatisation (gardées par la clé).

## Développer

```
cd web && npm install && npm run build && cd ..
STRATA_SOUND_DEV=1 STRATA_APP_DATA=./data cargo run
```

Puis http://127.0.0.1:8106 (ou `npm run dev` dans `web/`, avec `SOUND=http://127.0.0.1:8106`).

## Publier

Actions › Release › Run workflow avec la version (ex. `0.1.0`), ou une étiquette `v0.1.0`.
