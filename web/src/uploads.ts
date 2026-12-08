// Les fichiers en cours d'envoi (montrés dans la bibliothèque, le temps du transcodage).
import { toast } from '@strata/ui';
import { create } from 'zustand';
import { report, upload } from './api';
import type { Sound } from './types';

export const useUploads = create<{ names: { key: number; name: string }[] }>(() => ({ names: [] }));

let n = 0;
const AUDIO = /\.(wav|wave|mp3|aac|m4a|flac|ogg|oga|opus|aif|aiff|mp2|wma|ac3|caf)$/i;

/** Les fichiers son d'un glisser-déposer (ou d'un choix) : seulement du son (pas de vidéo). */
export function soundFiles(l: FileList | File[] | null | undefined): File[] {
  const all = Array.from(l ?? []);
  const ok = all.filter((f) => !f.type.startsWith('video/') && (f.type.startsWith('audio/') || AUDIO.test(f.name)));
  if (ok.length < all.length) toast(all.length - ok.length > 1 ? `${all.length - ok.length} fichiers ignorés : seulement du son` : `« ${all.find((f) => !ok.includes(f))?.name} » ignoré : seulement du son`, 'error');
  return ok;
}

/** Envoie des fichiers, un à la fois ; rend les sons importés. */
export async function sendFiles(files: File[]): Promise<Sound[]> {
  const out: Sound[] = [];
  const keys = files.map((f) => ({ key: ++n, name: f.name.replace(/\.[^.]+$/, '') }));
  useUploads.setState((s) => ({ names: [...s.names, ...keys] }));
  for (const [i, f] of files.entries()) {
    try {
      out.push(await upload<Sound>(f));
    } catch (e) {
      report(e);
    } finally {
      useUploads.setState((s) => ({ names: s.names.filter((x) => x.key !== keys[i].key) }));
    }
  }
  return out;
}
