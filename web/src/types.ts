// Ce que renvoie le serveur de Strata Sound.
export type End = 'stop' | 'loop';
export type Click = 'stop' | 'restart' | 'pause';
export type Mode = 'overlay' | 'single';

export interface Cart {
  id: string;
  slot: number;
  name: string;
  sound: string;
  color: string;
  key: string;
  startMs: number;
  endMs: number | null;
  fadeInMs: number;
  fadeOutMs: number;
  levelDb: number;
  end: End;
  /** Ce que fait un clic pendant la lecture. */
  click: Click;
  /** Son groupe : '' (aucun) ou un identifiant. */
  group?: string;
  /** La cartouche lancée à sa fin : '' (aucune), 'next' (la suivante de la page) ou un identifiant. */
  then: string;
}

export interface Page {
  id: string;
  name: string;
  layout: string;
  locked: boolean;
  /** La régie à qui elle est ; '' : toutes. */
  room?: string;
  carts: Cart[];
}

/** Un groupe de cartouches : une à la fois, ou baissées pendant que les autres jouent. */
export interface Group {
  id: string;
  name: string;
  single: boolean;
  /** Combien de dB en moins sous une cartouche d'un autre groupe (0 : non). */
  duckDb: number;
}

export interface Sound {
  id: string;
  name: string;
  durMs: number;
  frames: number;
  size: number;
  created: number;
  lufs?: number | null;
  peaks: number[];
}

export interface Deck {
  id: number;
  page: string;
  slot: number;
  cart: string;
  sound: string;
  name: string;
  color: string;
  posMs: number;
  durMs: number;
  startMs: number;
  fileMs: number;
  loop: boolean;
  fading: boolean;
  paused: boolean;
  faderDb: number;
  /** Baissée sous une autre cartouche (dB, 0 : non). */
  duckDb?: number;
  chain: boolean;
}

export interface Conf {
  output: string;
  mode: Mode;
  masterDb: number;
}

export interface Room {
  room: string;
  flow: string;
  conf: Conf;
  decks: Deck[];
  cued: [string, number][];
  /** La page montrée, choisie de dehors (API, OSC), et combien de fois. */
  page: [string, number] | null;
  peak: [number, number];
  hold: [number, number];
  lufs: number | null;
  tp: number | null;
  mxl: boolean;
  error: string | null;
  /** Blocs écrits en retard, et trous (silences) dans le flux, depuis le lancement. */
  late: number;
  holes: number;
  realtime: boolean;
}

export interface Station {
  id: string;
  name: string;
  /** Sa régie. */
  room: string;
  rooms: string[];
  any?: boolean;
}

/** Le poste qui commande une régie. */
export interface Hand {
  id: string;
  name: string;
}

export interface Me {
  user: { id: string; name: string; display: string; admin: boolean; lang: string; theme: string; station?: Station };
  rights: { play: boolean; edit: boolean };
  /** Les régies : `mine`, ce poste y a l'antenne ; `prep`, il la prépare ; `air`, `edit` : avec le droit
   * de la personne. */
  rooms: { name: string; air: boolean; mine: boolean; prep: boolean; edit: boolean }[];
  /** Ce poste, pour savoir s'il a la main. */
  hand: string | null;
  server: string;
  timezone: string | null;
  now: number;
  cockpit: string | null;
}

export interface Entry {
  at: number;
  room: string;
  page: string;
  pageName: string;
  slot: number;
  cart: string;
  name: string;
  durMs: number;
  station: string;
  user: string;
  by: 'ui' | 'api' | 'osc' | 'chain' | '';
}
