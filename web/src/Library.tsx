// La bibliothèque : tous les sons, où ils servent, leur niveau ; on y dépose des fichiers.
import { useState } from 'react';
import { Pencil, Trash2, Upload } from 'lucide-react';
import { Play } from './icons';
import { deleteSound, listen, lockedSound, renameSound } from './Nav';
import { useImporter } from './Servers';
import { sendFiles, takeFiles, useUploads } from './uploads';
import { mmss, num } from './util';
import { Wave } from './Wave';
import type { LibRights, Page, Sound } from './types';

export function Library({ sounds, pages, can }: { sounds: Sound[]; pages: Page[]; can: LibRights }) {
  const [q, setQ] = useState('');
  const [f, setF] = useState<'all' | 'used' | 'free'>('all');
  const [heard, setHeard] = useState<string | null>(null);
  const uploads = useUploads((s) => s.names);
  const importer = useImporter({ onFiles: (f) => void sendFiles(f), onTake: (...a) => void takeFiles(...a) });
  const uses = new Map<string, string[]>();
  for (const p of pages) for (const c of p.carts) uses.set(c.sound, [...new Set([...(uses.get(c.sound) ?? []), p.name])]);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const found = sounds.filter((s) => words.every((w) => s.name.toLowerCase().includes(w))).sort((a, b) => a.name.localeCompare(b.name, 'fr'));
  const of = { all: found, used: found.filter((s) => uses.has(s.id)), free: found.filter((s) => !uses.has(s.id)) };
  const hear = (id: string) => {
    const next = heard === id ? null : id;
    setHeard(next);
    listen(next, () => setHeard(null));
  };
  return (
    <main className="center log lib">
      <div className="bar">
        <input className="search" type="search" placeholder="Rechercher" value={q} onChange={(e) => setQ(e.target.value)} />
        <span className="sp" />
        {can.import && (
          <button type="button" className="btn" onClick={importer.start}>
            <Upload size={14} />
            Importer
          </button>
        )}
      </div>
      {importer.ui}
      <div className="tbl">
        <table>
          <thead>
            <tr>
              <th />
              <th>Nom</th>
              <th />
              <th>Durée</th>
              <th>LUFS</th>
              <th>Pages</th>
              <th>Ajouté</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {uploads.map((u) => (
              <tr key={u.key}>
                <td />
                <td className="nm dim">{u.name}</td>
                <td className="w">
                  <div className="part">
                    <i style={{ width: `${(u.pct ?? 0) * 100}%` }} />
                  </div>
                </td>
                <td colSpan={5} />
              </tr>
            ))}
            {of[f].map((s) => (
              <tr key={s.id}>
                <td className="act">
                  <button type="button" className={heard === s.id ? 'on' : ''} title="Écouter" onClick={() => hear(s.id)}>
                    <Play />
                  </button>
                </td>
                <td className="nm">{s.name}</td>
                <td className="w"><Wave peaks={s.peaks} bars={70} h={22} /></td>
                <td className="mono">{mmss(s.durMs)}</td>
                <td className="mono">{s.lufs == null || s.lufs <= -70 ? '—' : num(s.lufs)}</td>
                <td>{(uses.get(s.id) ?? []).map((p) => <span key={p} className="by">{p}</span>)}</td>
                <td className="dim">{new Date(s.created).toLocaleDateString('fr-FR', { day: 'numeric', month: 'short' })}</td>
                <td className="act end">
                  {can.rename && (
                    <button type="button" title="Renommer" onClick={() => void renameSound(s)}>
                      <Pencil size={14} />
                    </button>
                  )}
                  {can.delete && (
                    <button type="button" title={lockedSound(s, pages) ? 'Page verrouillée' : 'Supprimer'} disabled={lockedSound(s, pages)} onClick={() => void deleteSound(s, pages)}>
                      <Trash2 size={14} />
                    </button>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <div className="st-ltabs bottom bar">
        {([['all', 'Tous'], ['used', 'Utilisés'], ['free', 'Non utilisés']] as const).map(([v, label]) => (
          <button key={v} type="button" className={f === v ? 'on' : ''} onClick={() => setF(v)}>
            {label}
            <small>{of[v].length}</small>
          </button>
        ))}
      </div>
    </main>
  );
}
