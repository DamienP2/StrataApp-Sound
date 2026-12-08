// Les fichiers en cours d'envoi (montrés dans la bibliothèque, le temps du transcodage).
import { create } from 'zustand';
import { report, upload } from './api';
import type { Sound } from './types';

export const useUploads = create<{ names: { key: number; name: string }[] }>(() => ({ names: [] }));

let n = 0;
const AUDIO = /\.(wav|wave|mp3|aac|m4a|mp4|flac|ogg|oga|opus|aif|aiff|mp2|wma|ac3|caf|mov|mxf)$/i;

/** Les fichiers son d'un glisser-déposer (ou d'un choix). */
export function soundFiles(l: FileList | File[] | null | undefined): File[] {
  return Array.from(l ?? []).filter((f) => f.type.startsWith('audio/') || f.type.startsWith('video/') || AUDIO.test(f.name));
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
