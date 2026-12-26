// Les fichiers en cours d'envoi (montrés dans la bibliothèque, le temps du transcodage).
import { toast } from '@strata/ui';
import { create } from 'zustand';
import { api, report, upload } from './api';
import type { Sound } from './types';

export const useUploads = create<{ names: { key: number; name: string; page?: string; slot?: number; pct?: number }[] }>(() => ({ names: [] }));

let n = 0;
const AUDIO = /\.(wav|wave|mp3|aac|m4a|flac|ogg|oga|opus|aif|aiff|mp2|wma|ac3|caf)$/i;

/** Les fichiers son d'un glisser-déposer (ou d'un choix) : seulement du son (pas de vidéo). */
export function soundFiles(l: FileList | File[] | null | undefined): File[] {
  const all = Array.from(l ?? []);
  const ok = all.filter((f) => !f.type.startsWith('video/') && (f.type.startsWith('audio/') || AUDIO.test(f.name)));
  if (ok.length < all.length) toast(all.length - ok.length > 1 ? `${all.length - ok.length} fichiers ignorés : seulement du son` : `« ${all.find((f) => !ok.includes(f))?.name} » ignoré : seulement du son`, 'error');
  return ok;
}

/** Où vont des fichiers déposés sur une page : une case chacun, posés dès qu'ils sont importés. */
export interface Place {
  page: string;
  slots: number[];
  put: (slot: number, s: Sound) => Promise<unknown>;
}

/** Envoie des fichiers, un à la fois ; rend les sons importés. Ceux qui n'ont pas de case restent
 *  dans la bibliothèque. */
export const sendFiles = (files: File[], place?: Place) =>
  bring(
    files.map((f) => ({ name: f.name, get: (part) => upload<Sound>(f, part) })),
    place,
  );

/** Prend des sons d'un serveur de fichiers. */
export const takeFiles = (server: string, dir: string, names: string[]) => bring(names.map((name) => ({ name, get: () => api<Sound>('POST', `/api/ui/files/${encodeURIComponent(server)}/import`, { dir, name }) })));

async function bring(files: { name: string; get: (part: (p: number) => void) => Promise<Sound> }[], place?: Place): Promise<Sound[]> {
  const out: Sound[] = [];
  const keys = files.map((f, i) => ({ key: ++n, name: f.name.replace(/\.[^.]+$/, ''), page: place?.page, slot: place?.slots[i], pct: 0 }));
  useUploads.setState((s) => ({ names: [...s.names, ...keys] }));
  const set = (key: number, pct: number) => useUploads.setState((s) => ({ names: s.names.map((x) => (x.key === key ? { ...x, pct } : x)) }));
  for (const [i, f] of files.entries()) {
    try {
      const s = await f.get((p) => set(keys[i].key, p));
      out.push(s);
      const slot = place?.slots[i];
      if (slot !== undefined) await place?.put(slot, s);
    } catch (e) {
      report(e);
    } finally {
      useUploads.setState((s) => ({ names: s.names.filter((x) => x.key !== keys[i].key) }));
    }
  }
  const left = place ? out.length - place.slots.length : 0;
  if (left > 0) toast(left > 1 ? `${left} sons dans la bibliothèque : plus de case libre` : 'Un son dans la bibliothèque : plus de case libre');
  return out;
}
