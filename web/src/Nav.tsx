// La colonne de gauche : les pages (leur nombre de cartouches, un point rouge quand une des
// leurs joue, un cadenas sous le verrou antenne), ou la bibliothèque (les sons importés, à glisser sur une cartouche).
import { useRef, useState, type MouseEvent } from 'react';
import { LoaderCircle } from 'lucide-react';
import { confirmDialog, openContextMenu, promptDialog } from '@strata/ui';
import { api, call, report } from './api';
import { Lock, Play } from './icons';
import { stopPhones } from './phones';
import { SOUND_TYPE } from './Grid';
import { sendFiles, soundFiles, useUploads } from './uploads';
import { mmss } from './util';
import type { Deck, Page, Sound } from './types';

export function PagesNav({ pages, current, decks, canEdit, onPick }: { pages: Page[]; current?: string; decks: Deck[]; canEdit: boolean; onPick: (id: string) => void }) {
  const add = async () => {
    const name = await promptDialog({ title: 'Nouvelle page', label: 'Nom', confirm: 'Créer' });
    if (!name?.trim()) return;
    try {
      const p = await api<Page>('POST', '/api/ui/pages', { name });
      onPick(p.id);
    } catch (e) {
      report(e);
    }
  };
  const menu = (e: MouseEvent, p: Page) => {
    if (!canEdit || p.locked) return;
    openContextMenu(e, [
      {
        label: 'Renommer',
        onClick: async () => {
          const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: p.name, confirm: 'Renommer' });
          if (name?.trim()) void call('PUT', `/api/ui/pages/${p.id}`, { name });
        },
      },
      {
        label: 'Supprimer',
        danger: true,
        onClick: async () => {
          if (await confirmDialog({ title: `Supprimer « ${p.name} » ?`, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/ui/pages/${p.id}`);
        },
      },
    ]);
  };
  return (
    <nav className="nav">
      <div className="sec">Pages</div>
      {pages.map((p) => (
        <button key={p.id} type="button" className={`ni${p.id === current ? ' on' : ''}`} onClick={() => onPick(p.id)} onContextMenu={(e) => menu(e, p)}>
          <span className="g">{p.name}</span>
          {p.locked && <Lock />}
          {decks.some((d) => d.page === p.id) && <span className="pl" />}
          <small>{p.carts.length}</small>
        </button>
      ))}
      {canEdit && (
        <button type="button" className="ni add" onClick={() => void add()}>
          + Nouvelle page
        </button>
      )}
    </nav>
  );
}

/** L'écoute d'un son dans le navigateur (une à la fois). */
let preview: HTMLAudioElement | null = null;
export function listen(id: string | null, onEnd?: () => void) {
  preview?.pause();
  preview = null;
  if (!id) return;
  stopPhones();
  preview = new Audio(`/api/sounds/${id}/audio`);
  preview.onended = () => onEnd?.();
  void preview.play().catch(() => onEnd?.());
}

export function LibraryNav({ sounds, canEdit }: { sounds: Sound[]; canEdit: boolean }) {
  const [q, setQ] = useState('');
  const [over, setOver] = useState(false);
  const [heard, setHeard] = useState<string | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const uploads = useUploads((s) => s.names);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const list = sounds.filter((s) => words.every((w) => s.name.toLowerCase().includes(w))).sort((a, b) => a.name.localeCompare(b.name, 'fr'));
  const hear = (id: string) => {
    const next = heard === id ? null : id;
    setHeard(next);
    listen(next, () => setHeard(null));
  };
  const menu = (e: MouseEvent, s: Sound) => {
    if (!canEdit) return;
    openContextMenu(e, [
      {
        label: 'Renommer',
        onClick: async () => {
          const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: s.name, confirm: 'Renommer' });
          if (name?.trim()) void call('PUT', `/api/sounds/${s.id}`, { name });
        },
      },
      {
        label: 'Supprimer',
        danger: true,
        onClick: async () => {
          if (await confirmDialog({ title: `Supprimer « ${s.name} » ?`, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/sounds/${s.id}`);
        },
      },
    ]);
  };
  return (
    <nav
      className="nav"
      onDragOver={(e) => {
        if (!canEdit || !e.dataTransfer.types.includes('Files')) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && setOver(false)}
      onDrop={() => setOver(false)}
      style={over ? { background: 'var(--panel-2)' } : undefined}
    >
      <div className="sec">
        Sons<small>{sounds.length}</small>
      </div>
      <input className="search" type="search" placeholder="Rechercher" value={q} onChange={(e) => setQ(e.target.value)} />
      {list.map((s) => (
        <div
          key={s.id}
          className="ni"
          draggable
          onDragStart={(e) => {
            e.dataTransfer.setData(SOUND_TYPE, s.id);
            e.dataTransfer.effectAllowed = 'copy';
          }}
          onContextMenu={(e) => menu(e, s)}
        >
          <button type="button" className={`play${heard === s.id ? ' on' : ''}`} title="Écouter" onClick={() => hear(s.id)}>
            <Play />
          </button>
          <span className="g">{s.name}</span>
          <small>{mmss(s.durMs)}</small>
        </div>
      ))}
      {uploads.map((u) => (
        <div key={u.key} className="ni wait">
          <LoaderCircle size={13} className="st-spin" />
          <span className="g">{u.name}</span>
        </div>
      ))}
      {canEdit && (
        <>
          <button type="button" className="ni add" onClick={() => input.current?.click()}>
            + Importer
          </button>
          <input
            ref={input}
            type="file"
            multiple
            hidden
            accept="audio/*,.wav,.mp3,.aac,.m4a,.flac,.ogg,.opus,.aif,.aiff,.mp2"
            onChange={(e) => {
              void sendFiles(soundFiles(e.target.files));
              e.target.value = '';
            }}
          />
        </>
      )}
    </nav>
  );
}
