// La grille de cartouches d'une page : pastille, touche, nom, forme d'onde, durée (le compte à
// rebours pendant la lecture, l'avancée en aplat de sa couleur), ON / PRÊT, boucle, fondu,
// suivante. Un clic lance (ou arrête) ; en mode Modifier, un clic règle et on glisse pour
// déplacer. On y dépose un son de la bibliothèque, ou des fichiers.
import { useState, type DragEvent, type MouseEvent } from 'react';
import { confirmDialog, openContextMenu } from '@strata/ui';
import { call } from './api';
import { Fade, Loop, Next } from './icons';
import { sendFiles, soundFiles } from './uploads';
import { color, mmss, span } from './util';
import { Wave } from './Wave';
import type { Cart, Deck, Page, Sound } from './types';

interface Props {
  page: Page;
  sounds: Map<string, Sound>;
  decks: Deck[];
  cued: [string, number][];
  edit: boolean;
  canEdit: boolean;
  onPlay: (slot: number) => void;
  onOpen: (slot: number) => void;
}

export const SOUND_TYPE = 'application/x-strata-sound';
const SLOT_TYPE = 'application/x-strata-slot';

/** Pose un son dans une case : une nouvelle cartouche, ou le son d'une cartouche remplacé. */
export function putSound(page: Page, slot: number, s: Sound, sounds: Map<string, Sound>) {
  const c = page.carts.find((x) => x.slot === slot);
  const body: Partial<Cart> = c
    ? { ...c, sound: s.id, startMs: 0, endMs: null, name: c.name === sounds.get(c.sound)?.name ? '' : c.name }
    : { sound: s.id, key: 'auto', color: '' };
  return call('PUT', `/api/pages/${page.id}/carts/${slot}`, body);
}

export function Grid({ page, sounds, decks, cued, edit, canEdit, onPlay, onOpen }: Props) {
  const [over, setOver] = useState<number | null>(null);
  const [cols, rows] = page.layout.split('x').map(Number);
  const n = cols * rows;
  const dropOk = (e: DragEvent) => canEdit && (e.dataTransfer.types.includes(SOUND_TYPE) || e.dataTransfer.types.includes('Files') || (edit && e.dataTransfer.types.includes(SLOT_TYPE)));
  const drop = async (e: DragEvent, slot: number) => {
    e.preventDefault();
    e.stopPropagation();
    setOver(null);
    if (!canEdit) return;
    const id = e.dataTransfer.getData(SOUND_TYPE);
    const from = e.dataTransfer.getData(SLOT_TYPE);
    if (id) {
      const s = sounds.get(id);
      if (s) await putSound(page, slot, s, sounds);
    } else if (from !== '') {
      if (Number(from) !== slot) await call('POST', `/api/pages/${page.id}/swap`, { a: Number(from), b: slot });
    } else {
      const got = await sendFiles(soundFiles(e.dataTransfer.files));
      const all = new Map([...sounds, ...got.map((s) => [s.id, s] as const)]);
      // Le premier sur cette case, les suivants sur les cases vides d'après.
      const free = Array.from({ length: n }, (_, i) => i).filter((i) => i > slot && !page.carts.some((c) => c.slot === i));
      for (const [i, s] of got.entries()) {
        const at = i === 0 ? slot : free[i - 1];
        if (at === undefined) break;
        await putSound(page, at, s, all);
      }
    }
  };
  const menu = (e: MouseEvent, c: Cart) => {
    if (!canEdit) return;
    openContextMenu(e, [
      { label: 'Régler', onClick: () => onOpen(c.slot) },
      {
        label: 'Retirer',
        danger: true,
        onClick: async () => {
          if (await confirmDialog({ title: `Retirer « ${c.name} » ?`, confirm: 'Retirer', danger: true })) void call('DELETE', `/api/pages/${page.id}/carts/${c.slot}`);
        },
      },
    ]);
  };
  const small = rows >= 5;
  return (
    <div className="grid" lang="fr" style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, gridTemplateRows: `repeat(${rows}, minmax(0, 1fr))` }}>
      {Array.from({ length: n }, (_, slot) => {
        const c = page.carts.find((x) => x.slot === slot);
        const dnd = {
          onDragOver: (e: DragEvent) => {
            if (!dropOk(e)) return;
            e.preventDefault();
            setOver(slot);
          },
          onDragLeave: () => setOver((o) => (o === slot ? null : o)),
          onDrop: (e: DragEvent) => void drop(e, slot),
        };
        if (!c) {
          return (
            <div key={slot} className={`pad new${canEdit ? '' : ' idle'}${over === slot ? ' over' : ''}`} onClick={() => canEdit && onOpen(slot)} {...dnd}>
              {canEdit && <span>+</span>}
            </div>
          );
        }
        const s = sounds.get(c.sound);
        const { start, end, file, dur } = span(c, s);
        const d = [...decks].reverse().find((x) => x.page === page.id && x.cart === c.id);
        const p = d && d.durMs > 0 ? d.posMs / d.durMs : 0;
        const ready = !d && cued.some(([pg, sl]) => pg === page.id && sl === slot);
        return (
          <div
            key={slot}
            className={`pad${d ? ' play' : ''}${s ? '' : ' none'}${edit ? ' edit' : ''}${small ? ' small' : ''}${over === slot ? ' over' : ''}`}
            style={{ ['--c' as string]: color(c.color) }}
            draggable={edit && canEdit}
            onDragStart={(e) => e.dataTransfer.setData(SLOT_TYPE, String(slot))}
            onClick={() => (edit ? onOpen(slot) : onPlay(slot))}
            onContextMenu={(e) => menu(e, c)}
            {...dnd}
          >
            <div className="tint" />
            {d && <div className="prog" style={{ width: `${p * 100}%` }} />}
            <div className="hd">
              <span className="dot" />
              {d ? <span className="tag on">ON</span> : ready ? <span className="tag">PRÊT</span> : null}
              {c.key && <span className="cap">{c.key}</span>}
            </div>
            <b>{c.name || s?.name || '—'}</b>
            <div className="wv">{s && <Wave peaks={s.peaks} bars={48} h={22} from={file ? start / file : 0} to={file ? end / file : 1} progress={p} />}</div>
            <div className="ft">
              <span className="t">{d ? `−${mmss(d.durMs - d.posMs, true)}` : s ? mmss(dur) : '—'}</span>
              <span className="m">
                {(d ? d.loop : c.end === 'loop') && <Loop />}
                {(c.fadeInMs > 0 || c.fadeOutMs > 0) && <Fade />}
                {c.end === 'next' && <Next />}
              </span>
            </div>
          </div>
        );
      })}
    </div>
  );
}
