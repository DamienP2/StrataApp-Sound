// Le casque : une cartouche écoutée sur ce poste seulement (le son sort par le navigateur, jamais
// vers l'antenne), une seule à la fois, de son début à sa fin, avec son gain, ses fondus et sa
// boucle. Le volume du casque est gardé dans le navigateur.
import { create } from 'zustand';
import { span } from './util';
import type { Cart, Sound } from './types';

function keptVolume() {
  try {
    const v = localStorage.getItem('sound.phones');
    return v === null ? 0.8 : Math.min(1, Math.max(0, Number(v) || 0));
  } catch {
    return 0.8;
  }
}

export const usePhones = create<{ cart: string | null; name: string; vol: number }>(() => ({ cart: null, name: '', vol: keptVolume() }));

let audio: HTMLAudioElement | null = null;
let raf = 0;

export function stopPhones() {
  cancelAnimationFrame(raf);
  audio?.pause();
  audio = null;
  usePhones.setState({ cart: null, name: '' });
}

export function setPhonesVolume(v: number) {
  usePhones.setState({ vol: Math.min(1, Math.max(0, v)) });
  try {
    localStorage.setItem('sound.phones', String(v));
  } catch {
    /* sans stockage */
  }
}

/** Écoute une cartouche au casque (une autre écoute s'arrête) ; la même : arrêtée. */
export function listenCart(c: Cart, s: Sound | undefined, name: string) {
  const again = usePhones.getState().cart === c.id;
  stopPhones();
  if (again || !s) return;
  const { start, end } = span(c, s);
  const loop = c.end === 'loop' && end > start;
  const gain = 10 ** (c.levelDb / 20);
  const a = new Audio(`/api/sounds/${s.id}/audio`);
  audio = a;
  a.volume = 0;
  a.currentTime = start / 1000;
  const tick = () => {
    if (audio !== a) return;
    let t = a.currentTime * 1000;
    if (t >= end) {
      if (!loop) return stopPhones();
      a.currentTime = start / 1000;
      t = start;
    }
    let env = gain;
    if (c.fadeInMs > 0 && t - start < c.fadeInMs) env *= Math.max(0, (t - start) / c.fadeInMs);
    if (!loop && c.fadeOutMs > 0 && end - t < c.fadeOutMs) env *= Math.max(0, (end - t) / c.fadeOutMs);
    a.volume = Math.min(1, Math.max(0, env * usePhones.getState().vol));
    raf = requestAnimationFrame(tick);
  };
  a.onended = () => {
    if (audio !== a) return;
    if (!loop) return stopPhones();
    a.currentTime = start / 1000;
    void a.play();
  };
  usePhones.setState({ cart: c.id, name });
  void a
    .play()
    .then(() => {
      raf = requestAnimationFrame(tick);
    })
    .catch(() => audio === a && stopPhones());
}
