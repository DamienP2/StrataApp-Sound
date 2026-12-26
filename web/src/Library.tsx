// La bibliothèque : tous les sons, où ils servent, leur niveau ; on y dépose des fichiers.
import { useRef, useState } from 'react';
import { Pencil, Trash2, Upload } from 'lucide-react';
import { confirmDialog, promptDialog } from '@strata/ui';
import { call } from './api';
import { Play } from './icons';
import { listen } from './Nav';
import { sendFiles, soundFiles, useUploads } from './uploads';
import { mmss, num } from './util';
import { Wave } from './Wave';
import type { Page, Sound } from './types';

export function Library({ sounds, pages, canEdit }: { sounds: Sound[]; pages: Page[]; canEdit: boolean }) {
  const [q, setQ] = useState('');
  const [f, setF] = useState<'all' | 'used' | 'free'>('all');
  const [heard, setHeard] = useState<string | null>(null);
  const uploads = useUploads((s) => s.names);
  const input = useRef<HTMLInputElement>(null);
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
        {canEdit && (
          <button type="button" className="btn" onClick={() => input.current?.click()}>
            <Upload size={14} />
            Importer
          </button>
        )}
        <input ref={input} type="file" multiple hidden accept="audio/*,.wav,.mp3,.aac,.m4a,.flac,.ogg,.opus,.aif,.aiff,.mp2" onChange={(e) => { void sendFiles(soundFiles(e.target.files)); e.target.value = ''; }} />
      </div>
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
                  {canEdit && (
                    <>
                      <button type="button" title="Renommer" onClick={async () => { const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: s.name, confirm: 'Renommer' }); if (name?.trim()) void call('PUT', `/api/sounds/${s.id}`, { name }); }}>
                        <Pencil size={14} />
                      </button>
                      <button type="button" title="Supprimer" onClick={async () => { if (await confirmDialog({ title: `Supprimer « ${s.name} » ?`, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/sounds/${s.id}`); }}>
                        <Trash2 size={14} />
                      </button>
                    </>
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
