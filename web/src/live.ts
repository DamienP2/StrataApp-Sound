// Le temps réel (WebSocket `/api/live`) : les pages et la bibliothèque à chaque changement, les
// régies tant qu'elles bougent. Reconnecté tout seul.
import { create } from 'zustand';
import type { Group, Hand, Page, Room, Sound } from './types';

interface Live {
  connected: boolean;
  pages: Page[];
  sounds: Sound[];
  groups: Group[];
  /** Ce qu'on peut annuler, rétablir. */
  steps: [number, number];
  rooms: Room[];
  /** Le poste qui commande chaque régie. */
  hands: Record<string, Hand>;
  loaded: boolean;
}

export const useLive = create<Live>(() => ({ connected: false, pages: [], sounds: [], groups: [], steps: [0, 0], rooms: [], hands: {}, loaded: false }));

let started = false;

export function connect() {
  if (started) return;
  started = true;
  const open = () => {
    const ws = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/api/live`);
    ws.onopen = () => useLive.setState({ connected: true });
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data as string);
      if (m.t === 'lib') useLive.setState({ pages: m.pages, sounds: m.sounds, groups: m.groups, steps: m.steps, loaded: true });
      else if (m.t === 'live') useLive.setState({ rooms: m.rooms, hands: m.hands });
    };
    ws.onclose = () => {
      useLive.setState({ connected: false });
      setTimeout(open, 1000);
    };
  };
  open();
}
