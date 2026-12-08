// Ce que renvoie le serveur de Strata Sound.
export type End = 'stop' | 'loop' | 'next';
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
}

export interface Page {
  id: string;
  name: string;
  layout: string;
  carts: Cart[];
}

export interface Sound {
  id: string;
  name: string;
  durMs: number;
  frames: number;
  size: number;
  created: number;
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
  faderDb: number;
  then: End;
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
  peak: [number, number];
  hold: [number, number];
  lufs: number | null;
  tp: number | null;
  mxl: boolean;
  error: string | null;
}

export interface Station {
  id: string;
  name: string;
  rooms: string[];
  any?: boolean;
}

export interface Me {
  user: { id: string; name: string; display: string; admin: boolean; lang: string; theme: string; station?: Station };
  rights: { play: boolean; edit: boolean };
  rooms: { name: string; air: boolean; mine: boolean }[];
  server: string;
  timezone: string | null;
  now: number;
  cockpit: string | null;
}

export interface Dest {
  id: string;
  name: string;
  kind: string;
  room: string | null;
}
