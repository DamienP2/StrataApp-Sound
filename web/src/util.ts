// Les petites choses partagées : couleurs des cartouches, temps, niveaux, touches.
import type { Cart, Sound } from './types';

export const COLORS: Record<string, string> = {
  r: '#e11d48',
  o: '#f59e0b',
  y: '#eab308',
  g: '#10b981',
  t: '#2dd4bf',
  b: '#3b82f6',
  v: '#8b5cf6',
  s: '#64748b',
};

export const color = (c: string) => COLORS[c] ?? COLORS.b;

/** « 2:10 » ; `ceil` : arrondi au-dessus (un compte à rebours). */
export function mmss(ms: number, ceil = false) {
  const s = Math.max(0, ceil ? Math.ceil(ms / 1000) : Math.round(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
}

/** « 0:04.2 ». */
export function mmssd(ms: number) {
  const d = Math.max(0, Math.round(ms / 100));
  const s = Math.floor(d / 10);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}.${d % 10}`;
}

/** Un instant au centième : « 1:04.25 ». */
export function cs(ms: number) {
  const c = Math.max(0, Math.round(ms / 10));
  const s = Math.floor(c / 100);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}.${String(c % 100).padStart(2, '0')}`;
}

/** Un instant tapé (« 1:04.25 », « 64,25 »), en ms ; null : illisible. */
export function parseTime(t: string): number | null {
  const m = /^(?:(\d+):)?(\d+(?:[.,]\d*)?)$/.exec(t.trim());
  return m ? Math.round((Number(m[1] ?? 0) * 60 + Number(m[2].replace(',', '.'))) * 1000) : null;
}

/** « −3 dB », « −∞ ». */
export function dbText(db: number) {
  if (db <= -60) return '−∞';
  const v = Math.round(db * 10) / 10;
  return `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v)} dB`;
}

/** Le gain qui ramène un son à −23 LUFS (EBU R 128), au demi-dB, sans que sa crête dépasse −1 dBFS ;
 *  null : muet, ou pas encore mesuré. */
export function autoGain(s: Sound): number | null {
  if (s.lufs == null || s.lufs <= -70) return null;
  const top = Math.max(1, ...s.peaks) / 255;
  const db = Math.min(-23 - s.lufs, -1 - 20 * Math.log10(top), 12);
  return Math.floor(db * 2) / 2;
}

/** Un nombre avec le signe moins typographique. */
export const num = (v: number, d = 1) => (v < 0 ? '−' : '') + Math.abs(v).toFixed(d);

/** La partie du son jouée par une cartouche (ms). */
export function span(c: Cart, s?: Sound) {
  const file = s?.durMs ?? 0;
  const start = Math.min(c.startMs, file);
  const end = Math.max(start, Math.min(c.endMs ?? file, file));
  return { start, end, file, dur: end - start };
}

/** Le fader : 0 à 1 → dB (0,8 : 0 dB ; 1 : +6 dB ; 0 : −∞). */
export function posToDb(p: number) {
  if (p <= 0.005) return -90;
  if (p <= 0.8) return Math.max(-60, 60 * (p / 0.8 - 1));
  return ((p - 0.8) / 0.2) * 6;
}

export function dbToPos(db: number) {
  if (db <= -60) return 0;
  if (db <= 0) return 0.8 * (1 + db / 60);
  return Math.min(1, 0.8 + (db / 6) * 0.2);
}

/** La touche d'un évènement clavier, telle que les cartouches la notent. */
export function keyName(e: KeyboardEvent) {
  if (/^F([1-9]|1[0-2])$/.test(e.key)) return e.key;
  // Les chiffres d'où qu'ils viennent (rangée du haut d'un clavier AZERTY, pavé numérique).
  const d = /^(Digit|Numpad)([0-9])$/.exec(e.code);
  if (d) return d[2];
  if (e.key.length === 1 && /[0-9a-z]/i.test(e.key)) return e.key.toUpperCase();
  return null;
}
