// Les pages en onglets (leur nombre de cartouches, un point rouge quand une des leurs joue, un
// cadenas sous le verrou antenne ; on y glisse un son, des fichiers ou une cartouche : l'onglet
// s'ouvre, ou prend la première case libre), et, pour modifier, les sons à glisser sur la grille.
import { Fragment, useEffect, useState, type DragEvent, type MouseEvent } from 'react';
import { LoaderCircle, Plus } from 'lucide-react';
import { confirmDialog, openContextMenu, promptDialog } from '@strata/ui';
import { call, report } from './api';
import { Lock, Play } from './icons';
import { stopPhones } from './phones';
import { PageDialog } from './PageDialog';
import { SLOT_TYPE, SOUND_TYPE, dropFiles, droppable, freeSlots, putSound } from './Grid';
import { useImporter } from './Servers';
import { sendFiles, soundFiles, takeFiles, useUploads } from './uploads';
import { mmss } from './util';
import type { Deck, LibRights, Page, Right, Sound } from './types';

export function PagesNav({ pages: all, rooms, sounds, current, decks, canNew, canImport, edits, giveTo, onPick }: { pages: Page[]; rooms: string[]; sounds: Map<string, Sound>; current?: string; decks: Deck[]; canNew: boolean; canImport: boolean; edits: (r: Right, p: Page) => boolean; giveTo: string[]; onPick: (id: string) => void }) {
  // Celles de chaque régie, puis celles de toutes.
  const rank = (p: Page) => (rooms.indexOf(p.room ?? '') + rooms.length + 1) % (rooms.length + 1);
  const pages = [...all].sort((a, b) => rank(a) - rank(b));
  const [dialog, setDialog] = useState<Page | 'new' | null>(null);
  const [over, setOver] = useState<string | null>(null);
  // Tenu une demi-seconde au-dessus d'un onglet : la page s'ouvre, pour choisir la case.
  useEffect(() => {
    if (!over || over === current) return;
    const id = setTimeout(() => onPick(over), 500);
    return () => clearTimeout(id);
  }, [over]);
  const drop = async (e: DragEvent, p: Page) => {
    e.preventDefault();
    e.stopPropagation();
    setOver(null);
    const id = e.dataTransfer.getData(SOUND_TYPE);
    const from = e.dataTransfer.getData(SLOT_TYPE);
    const free = freeSlots(p);
    if (from) {
      const [a, slot] = JSON.parse(from) as [string, number];
      if (a !== p.id) await call('POST', `/api/ui/pages/${a}/carts/${slot}/move`, { page: p.id });
    } else if (id) {
      const s = sounds.get(id);
      if (!free.length) report(new Error('this page is full'));
      else if (s) await putSound(p, free[0], s, sounds);
    } else {
      await dropFiles(p, free, soundFiles(e.dataTransfer.files), sounds);
    }
  };
  const menu = (e: MouseEvent, p: Page) => {
    const pages = edits('sound.pages', p);
    const del = edits('sound.pages.delete', p);
    if (!pages && !del) return;
    openContextMenu(e, [
      {
        label: 'Régler',
        disabled: p.locked || !pages,
        onClick: () => setDialog(p),
      },
      {
        label: 'Dupliquer',
        disabled: !pages,
        onClick: async () => {
          const c = (await call('POST', `/api/ui/pages/${p.id}/copy`)) as Page | undefined;
          if (c) onPick(c.id);
        },
      },
      {
        label: 'Exporter',
        disabled: !pages,
        onClick: () => {
          const a = document.createElement('a');
          a.href = `/api/ui/pages/${p.id}/export`;
          a.download = '';
          a.click();
        },
      },
      {
        label: 'Supprimer',
        danger: true,
        disabled: p.locked || !del,
        onClick: async () => {
          if (await confirmDialog({ title: `Supprimer « ${p.name} » ?`, confirm: 'Supprimer', danger: true })) void call('DELETE', `/api/ui/pages/${p.id}`);
        },
      },
    ]);
  };
  return (
    <div className="st-ltabs top pages">
      {pages.map((p, i) => (
        <Fragment key={p.id}>
        {i > 0 && rank(p) !== rank(pages[i - 1]) && <span className="cut" />}
        <button
          type="button"
          title={rooms.length > 1 ? rooms[rank(p)] ?? 'Toutes les régies' : undefined}
          className={`${p.id === current ? 'on' : ''}${over === p.id ? ' over' : ''}`}
          onClick={() => onPick(p.id)}
          onContextMenu={(e) => menu(e, p)}
          onDragOver={(e) => {
            if (!edits('sound.carts', p) || p.locked || !droppable(e, canImport)) return;
            e.preventDefault();
            setOver(p.id);
          }}
          onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOver((o) => (o === p.id ? null : o))}
          onDrop={(e) => edits('sound.carts', p) && !p.locked && droppable(e, canImport) && void drop(e, p)}
        >
          {decks.some((d) => d.page === p.id) && <span className="pl" />}
          {p.name}
          {p.locked && <Lock />}
          <small>{p.carts.length}</small>
        </button>
        </Fragment>
      ))}
      {canNew && (
        <button type="button" className="add" title="Nouvelle page" aria-label="Nouvelle page" onClick={() => setDialog('new')}>
          <Plus size={15} />
        </button>
      )}
      {dialog && <PageDialog page={dialog === 'new' ? undefined : dialog} rooms={giveTo} onDone={(p) => onPick(p.id)} onClose={() => setDialog(null)} />}
    </div>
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

export async function renameSound(s: Sound) {
  const name = await promptDialog({ title: 'Renommer', label: 'Nom', value: s.name, confirm: 'Renommer' });
  if (name?.trim()) await call('PUT', `/api/sounds/${s.id}`, { name });
}

/** Un son qui sert sur une page verrouillée ne se supprime pas. */
export const lockedSound = (s: Sound, pages: Page[]) => pages.some((p) => p.locked && p.carts.some((c) => c.sound === s.id));

/** Supprime un son ; s'il sert, la question dit combien de cartouches n'auront plus de son, et où. */
export async function deleteSound(s: Sound, pages: Page[]) {
  const used = pages.filter((p) => p.carts.some((c) => c.sound === s.id));
  const n = used.reduce((t, p) => t + p.carts.filter((c) => c.sound === s.id).length, 0);
  const message = n ? `${n} cartouche${n > 1 ? 's' : ''} sans son : ${used.map((p) => p.name).join(', ')}` : undefined;
  if (await confirmDialog({ title: `Supprimer « ${s.name} » ?`, message, confirm: 'Supprimer', danger: true })) await call('DELETE', `/api/sounds/${s.id}`);
}

export function LibraryNav({ sounds, pages, can }: { sounds: Sound[]; pages: Page[]; can: LibRights }) {
  const [q, setQ] = useState('');
  const [over, setOver] = useState(false);
  const [heard, setHeard] = useState<string | null>(null);
  const importer = useImporter({ onFiles: (f) => void sendFiles(f), onTake: (...a) => void takeFiles(...a) });
  const uploads = useUploads((s) => s.names);
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  const list = sounds.filter((s) => words.every((w) => s.name.toLowerCase().includes(w))).sort((a, b) => a.name.localeCompare(b.name, 'fr'));
  const hear = (id: string) => {
    const next = heard === id ? null : id;
    setHeard(next);
    listen(next, () => setHeard(null));
  };
  const menu = (e: MouseEvent, s: Sound) => {
    if (!can.rename && !can.delete) return;
    openContextMenu(e, [
      {
        label: 'Renommer',
        disabled: !can.rename,
        onClick: () => void renameSound(s),
      },
      {
        label: 'Supprimer',
        danger: true,
        disabled: !can.delete || lockedSound(s, pages),
        onClick: () => void deleteSound(s, pages),
      },
    ]);
  };
  return (
    <nav
      className="nav"
      onDragOver={(e) => {
        if (!can.import || !e.dataTransfer.types.includes('Files')) return;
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
      {can.import && (
        <>
          <button type="button" className="ni add" onClick={importer.start}>
            + Importer
          </button>
          {importer.ui}
        </>
      )}
    </nav>
  );
}
