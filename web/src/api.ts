// Le client de l'API de Sound : JSON, erreurs avec leur statut HTTP. Le Core relaie Sound et
// ajoute l'identité ; une session expirée (401) renvoie à la connexion du Core.
import { toast } from '@strata/ui';

export class ApiError extends Error {
  constructor(public status: number, message: string) {
    super(message);
  }
}

export async function api<T = unknown>(method: string, path: string, body?: unknown): Promise<T> {
  let res: Response;
  try {
    res = await fetch(path, { method, credentials: 'same-origin', headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
  } catch {
    throw new ApiError(0, 'the server does not answer');
  }
  if (res.status === 401) location.reload();
  if (!res.ok) throw new ApiError(res.status, (await res.text()) || res.statusText);
  const text = await res.text();
  return (text ? JSON.parse(text) : undefined) as T;
}

/** Un fichier envoyé tel quel (transcodé par le serveur) ; `onPart` : la part envoyée, 0 à 1. */
export const upload = <T>(file: File, onPart?: (p: number) => void) => send<T>(`/api/sounds?name=${encodeURIComponent(file.name)}`, file, onPart);

export function send<T>(url: string, file: File, onPart?: (p: number) => void): Promise<T> {
  return new Promise((ok, no) => {
    const x = new XMLHttpRequest();
    x.open('POST', url);
    x.setRequestHeader('Content-Type', 'application/octet-stream');
    x.upload.onprogress = (e) => e.lengthComputable && onPart?.(e.loaded / e.total);
    x.onerror = () => no(new ApiError(0, 'the server does not answer'));
    x.onload = () => {
      if (x.status < 200 || x.status > 299) return no(new ApiError(x.status, x.responseText || x.statusText));
      try {
        ok(JSON.parse(x.responseText) as T);
      } catch (e) {
        no(e as Error);
      }
    };
    x.send(file);
  });
}

const FR: Record<string, string> = {
  'the server does not answer': 'Le serveur ne répond pas',
  'you are not allowed to do this': 'Pas permis',
  'this computer is not a declared station': 'Cet ordinateur n’est pas un poste déclaré',
  'this station has no access to this control room': 'Ce poste n’a pas accès à cette régie',
  'this station does not prepare this control room': 'Ce poste ne prépare pas cette régie',
  'this cart has no sound': 'Cartouche sans son',
  'no such sound': 'Son introuvable',
  'no such page': 'Page introuvable',
  'no such cart': 'Cartouche introuvable',
  'the sound storage is full': 'Stockage plein',
  'only sound files': 'Seulement des fichiers son (pas de vidéo)',
  'this page is locked': 'Page verrouillée',
  'this sound is used on a locked page': 'Son utilisé sur une page verrouillée',
  'this page is full': 'Page pleine',
  'this page belongs to another control room': 'Page d’une autre régie',
  'changed by someone else since': 'Modifié depuis par quelqu’un d’autre',
  'this is not a Sound page': 'Ce n’est pas une page de Sound',
  'the file server does not answer': 'Le serveur de fichiers ne répond pas',
  'too many groups': 'Trop de groupes',
};

/** Une erreur dite à la personne, en français. */
export function report(e: unknown) {
  const m = (e as Error)?.message ?? String(e);
  const held = /^in the hands of (.*)$/.exec(m)?.[1];
  const fr = held !== undefined ? `Main : ${held}` : FR[m] ?? (m.startsWith('this is not a sound file') ? 'Ce n’est pas un fichier son' : m);
  toast(fr, 'error');
}

/** Un appel dont l'erreur est dite. */
export function call(method: string, path: string, body?: unknown) {
  return api(method, path, body).catch(report);
}
