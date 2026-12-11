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

/** Un fichier envoyé tel quel (transcodé par le serveur). */
export async function upload<T>(file: File): Promise<T> {
  const res = await fetch(`/api/sounds?name=${encodeURIComponent(file.name)}`, { method: 'POST', credentials: 'same-origin', headers: { 'Content-Type': 'application/octet-stream' }, body: file });
  if (!res.ok) throw new ApiError(res.status, (await res.text()) || res.statusText);
  return (await res.json()) as T;
}

const FR: Record<string, string> = {
  'the server does not answer': 'Le serveur ne répond pas',
  'you are not allowed to do this': 'Pas permis',
  'this computer is not a workstation of a control room': 'Ce poste n’est pas dans une régie',
  'this workstation is not in this control room': 'Ce poste n’est pas dans cette régie',
  'this output is used by another control room': 'Sortie prise par une autre régie',
  'this cart has no sound': 'Cartouche sans son',
  'no such sound': 'Son introuvable',
  'no such page': 'Page introuvable',
  'no such cart': 'Cartouche introuvable',
  'the sound storage is full': 'Stockage plein',
  'only sound files': 'Seulement des fichiers son (pas de vidéo)',
  'this page is locked': 'Page verrouillée',
};

/** Une erreur dite à la personne, en français. */
export function report(e: unknown) {
  const m = (e as Error)?.message ?? String(e);
  const fr = FR[m] ?? (m.startsWith('this is not a sound file') ? 'Ce n’est pas un fichier son' : m);
  toast(fr, 'error');
}

/** Un appel dont l'erreur est dite. */
export function call(method: string, path: string, body?: unknown) {
  return api(method, path, body).catch(report);
}
