// La grille de cartouches d'une page : pastille, touche, nom, forme d'onde, durée (le compte à
// rebours pendant la lecture, l'avancée en aplat de sa couleur), ON / PAUSE / PRÊT, le casque,
// puis LOOP / STOP (la fin, choisie sans la lancer). Un clic lance (ou ce que dit son réglage) ;
// en mode Modifier, un clic règle et on glisse pour déplacer. On y dépose un son de la
// bibliothèque, ou des fichiers. Sous le verrou antenne, rien ne se modifie.
import { useState, type DragEvent, type MouseEvent } from 'react';
import { confirmDialog, openContextMenu } from '@strata/ui';
import { call } from './api';
import { ArrowDownToLine, Repeat } from 'lucide-react';
import { Headphones, Next } from './icons';
import { listenCart, usePhones } from './phones';
import { sendFiles, soundFiles, useUploads } from './uploads';
import { color, mmss, span } from './util';
import { Wave } from './Wave';
import type { Cart, Deck, End, Page, Sound, Group } from './types';

interface Props {
  groups: Group[];
  page: Page;
  sounds: Map<string, Sound>;
  decks: Deck[];
  cued: [string, number][];
  edit: boolean;
  canEdit: boolean;
  /** Déposer des fichiers : importer des sons. */
  canImport: boolean;
  /** LOOP / STOP permis (exploiter ou préparer). */
  canEnd: boolean;
  /** Ce poste envoie à l'antenne (sinon : préparation). */
  air: boolean;
  onPlay: (slot: number) => void;
  onOpen: (slot: number) => void;
}

export const SOUND_TYPE = 'application/x-strata-sound';
export const SLOT_TYPE = 'application/x-strata-slot';
const has = (e: DragEvent, t: string) => e.dataTransfer.types.includes(t);
/** Ce qu'une page accepte : un son, des fichiers, une cartouche. */
export const droppable = (e: DragEvent, files: boolean) => has(e, SOUND_TYPE) || (files && has(e, 'Files')) || has(e, SLOT_TYPE);
/** Les cases libres d'une page, à partir de `from`. */
export function freeSlots(page: Page, from = 0) {
  const [cols, rows] = page.layout.split('x').map(Number);
  return Array.from({ length: cols * rows }, (_, i) => i).filter((i) => i >= from && !page.carts.some((c) => c.slot === i));
}
/** Des fichiers sur une page : posés un par case. */
export function dropFiles(page: Page, slots: number[], files: File[], sounds: Map<string, Sound>) {
  return sendFiles(files, { page: page.id, slots: slots.slice(0, files.length), put: (slot, s) => putSound(page, slot, s, sounds) });
}

/** Pose un son dans une case : une nouvelle cartouche, ou le son d'une cartouche remplacé. */
export function putSound(page: Page, slot: number, s: Sound, sounds: Map<string, Sound>) {
  const c = page.carts.find((x) => x.slot === slot);
  const body: Partial<Cart> = c
    ? { ...c, sound: s.id, startMs: 0, endMs: null, name: c.name === sounds.get(c.sound)?.name ? '' : c.name }
    : { sound: s.id, key: 'auto', color: '' };
  return call('PUT', `/api/ui/pages/${page.id}/carts/${slot}`, body);
}

export function Grid({ page, groups, sounds, decks, cued, edit, canEdit, canImport, canEnd, air, onPlay, onOpen }: Props) {
  const [over, setOver] = useState<number | null>(null);
  /** Combien de sons tombent (des fichiers : un par case libre à partir de celle-ci). */
  const [count, setCount] = useState(1);
  /** Une cartouche glissée : elle échange sa place. */
  const [swap, setSwap] = useState(false);
  const uploads = useUploads((s) => s.names);
  const heard = usePhones((s) => s.cart);
  const [cols, rows] = page.layout.split('x').map(Number);
  const n = cols * rows;
  const editable = canEdit && !page.locked;
  const dropOk = (e: DragEvent) => editable && droppable(e, canImport);
  const drop = async (e: DragEvent, slot: number) => {
    e.preventDefault();
    e.stopPropagation();
    setOver(null);
    if (!dropOk(e)) return;
    const id = e.dataTransfer.getData(SOUND_TYPE);
    const from = e.dataTransfer.getData(SLOT_TYPE);
    if (id) {
      const s = sounds.get(id);
      if (s) await putSound(page, slot, s, sounds);
    } else if (from) {
      const [p, a] = JSON.parse(from) as [string, number];
      if (p !== page.id || a !== slot) await call('POST', `/api/ui/pages/${p}/carts/${a}/move`, { page: page.id, slot });
    } else {
      // Le premier sur cette case, les suivants sur les cases libres d'après.
      await dropFiles(page, [slot, ...freeSlots(page, slot + 1)], soundFiles(e.dataTransfer.files), sounds);
    }
  };
  const menu = (e: MouseEvent, c: Cart) => {
    if (!editable) return;
    openContextMenu(e, [
      { label: 'Régler', onClick: () => onOpen(c.slot) },
      { label: 'Dupliquer', onClick: () => void call('POST', `/api/ui/pages/${page.id}/carts/${c.slot}/copy`) },
      {
        label: 'Retirer',
        danger: true,
        onClick: async () => {
          if (await confirmDialog({ title: `Retirer « ${c.name} » ?`, confirm: 'Retirer', danger: true })) void call('DELETE', `/api/ui/pages/${page.id}/carts/${c.slot}`);
        },
      },
    ]);
  };
  const setEnd = (e: MouseEvent, c: Cart, end: End) => {
    e.stopPropagation();
    if (c.end !== end) void call('PUT', `/api/ui/pages/${page.id}/carts/${c.slot}/end`, { end });
  };
  const small = rows >= 5;
  const targets = over === null ? [] : [over, ...freeSlots(page, over + 1)].slice(0, count);
  return (
    <div className={`grid${air ? '' : ' prep'}${over === null ? '' : ' drag'}`} lang="fr" style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))`, gridTemplateRows: `repeat(${rows}, minmax(0, 1fr))` }}>
      {Array.from({ length: n }, (_, slot) => {
        const c = page.carts.find((x) => x.slot === slot);
        const dnd = {
          onDragOver: (e: DragEvent) => {
            if (!dropOk(e)) return;
            e.preventDefault();
            setOver(slot);
            setCount(has(e, 'Files') ? Math.max(1, e.dataTransfer.items.length) : 1);
            setSwap(has(e, SLOT_TYPE));
          },
          // Passer sur ce que montre la case n'est pas la quitter.
          onDragLeave: (e: DragEvent) => {
            if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver((o) => (o === slot ? null : o));
          },
          onDrop: (e: DragEvent) => void drop(e, slot),
        };
        const at = targets.indexOf(slot);
        const drop1 = at >= 0 && (
          <div className="fall">
            <ArrowDownToLine size={18} />
            {c ? (swap ? 'Échanger' : 'Remplacer') : count > 1 ? at + 1 : null}
          </div>
        );
        const up = uploads.find((u) => u.page === page.id && u.slot === slot);
        if (!c) {
          return (
            <div key={slot} className={`pad new${editable ? '' : ' idle'}${edit ? ' edit' : ''}${at >= 0 ? ' over' : ''}${up ? ' up' : ''}`} onClick={() => editable && !up && onOpen(slot)} {...dnd}>
              {up ? (
                <>
                  <b>{up.name}</b>
                  <i style={{ width: `${(up.pct ?? 0) * 100}%` }} />
                </>
              ) : (
                drop1 || (editable && <span>+</span>)
              )}
            </div>
          );
        }
        const s = sounds.get(c.sound);
        const name = c.name || s?.name || '—';
        const { start, end, file, dur } = span(c, s);
        const d = [...decks].reverse().find((x) => x.cart === c.id);
        const p = d && d.durMs > 0 ? d.posMs / d.durMs : 0;
        const left = d ? d.durMs - d.posMs : 0;
        const ready = !d && cued.some(([pg, sl]) => pg === page.id && sl === slot);
        const loop = c.end === 'loop';
        return (
          <div
            key={slot}
            className={`pad${d ? ' play' : ''}${s ? '' : ' none'}${edit ? ' edit' : ''}${small ? ' small' : ''}${at >= 0 ? ' over' : ''}`}
            style={{ ['--c' as string]: color(c.color) }}
            draggable={edit && editable}
            onDragStart={(e) => e.dataTransfer.setData(SLOT_TYPE, JSON.stringify([page.id, slot]))}
            onClick={() => (edit ? onOpen(slot) : onPlay(slot))}
            onContextMenu={(e) => menu(e, c)}
            {...dnd}
          >
            {d && <div className="prog" style={{ width: `${p * 100}%` }} />}
            <div className="hd">
              <b>{name}</b>
              {c.key && <span className="cap">{c.key}</span>}
            </div>
            {c.group && <span className="g">{groups.find((g) => g.id === c.group)?.name}</span>}
            <div className="wv">{s && <Wave peaks={s.peaks} bars={56} h={30} from={file ? start / file : 0} to={file ? end / file : 1} progress={p} head={false} />}</div>
            <div className="ft">
              <span className={`t${d && !d.loop && left < 10_000 ? ' end' : ''}`}>{d ? `−${mmss(left, true)}` : s ? mmss(dur) : '—'}</span>
              {d?.paused ? <span className="tag">PAUSE</span> : ready ? <span className="tag">PRÊT</span> : null}
              <span className="sp" />
              {c.then && <Next />}
              <button type="button" className={`pb${loop ? ' on' : ''}`} title="Boucle" aria-label="Boucle" aria-pressed={loop} disabled={!canEnd} onClick={(e) => setEnd(e, c, loop ? 'stop' : 'loop')}>
                <Repeat size={13} />
              </button>
              <button
                type="button"
                className={`pb hp${heard === c.id ? ' on' : ''}`}
                title="Casque"
                aria-label="Casque"
                disabled={!s}
                onClick={(e) => {
                  e.stopPropagation();
                  listenCart(c, s, name);
                }}
              >
                <Headphones />
              </button>
            </div>
            {drop1}
          </div>
        );
      })}
    </div>
  );
}
