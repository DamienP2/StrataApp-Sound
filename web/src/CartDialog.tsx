// Le réglage d'une cartouche : son fichier, son début et sa fin sur la forme d'onde, ses fondus
// d'entrée et de sortie (ms), son gain, ce que fait un clic pendant sa lecture, sa fin (STOP,
// LOOP), la cartouche qu'elle lance à sa fin, sa touche, sa couleur.
import { useEffect, useRef, useState, type PointerEvent as RPointerEvent } from 'react';
import { Dropdown, Modal, confirmDialog } from '@strata/ui';
import { api, call, report } from './api';
import { Play, Stop } from './icons';
import { autoGain, COLORS, keyName, mmssd } from './util';
import { sendFiles, soundFiles } from './uploads';
import { Wave } from './Wave';
import type { Cart, Click, End, Group, Page, Sound } from './types';

const CLICKS: [Click, string][] = [
  ['stop', 'Arrêter'],
  ['restart', 'Relancer'],
  ['pause', 'Pause'],
];

export function CartDialog({ page, pages, slot, sounds, groups, onClose }: { page: Page; pages: Page[]; slot: number; sounds: Sound[]; groups: Group[]; onClose: () => void }) {
  const was = page.carts.find((c) => c.slot === slot);
  const [c, setC] = useState<Cart>(
    was ?? { id: '', slot, name: '', sound: '', color: Object.keys(COLORS)[slot % 8], key: 'auto', startMs: 0, endMs: null, fadeInMs: 0, fadeOutMs: 0, levelDb: 0, end: 'stop', click: 'stop', then: '' },
  );
  const nameOf = (x: Cart) => x.name || sounds.find((y) => y.id === x.sound)?.name || '—';
  const chains = [
    { value: '', label: 'Rien' },
    { value: 'next', label: 'La suivante' },
    ...pages.flatMap((p) => p.carts.filter((x) => x.sound && x.id !== was?.id).map((x) => ({ value: x.id, label: nameOf(x), group: p.name, note: x.key }))),
  ];
  const set = (v: Partial<Cart>) => setC((x) => ({ ...x, ...v }));
  // Un son importé ici : pris tout de suite, avant que la liste ne l'apporte.
  const [mine, setMine] = useState<Sound[]>([]);
  const all = [...sounds, ...mine.filter((m) => !sounds.some((x) => x.id === m.id))];
  const s = all.find((x) => x.id === c.sound);
  const pick = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);
  const take = async (l: FileList | null | undefined) => {
    const f = soundFiles(l).slice(0, 1);
    if (!f.length) return;
    setBusy(true);
    const [got] = await sendFiles(f);
    setBusy(false);
    if (!got) return;
    stop();
    setMine((m) => [...m, got]);
    set({ sound: got.id, startMs: 0, endMs: null, name: c.name === s?.name ? '' : c.name });
  };
  const file = s?.durMs ?? 0;
  const start = Math.min(c.startMs, file);
  const end = Math.max(start, Math.min(c.endMs ?? file, file));
  const ed = useRef<HTMLDivElement>(null);
  const [waitKey, setWaitKey] = useState(false);
  const [head, setHead] = useState<number | null>(null);
  const audio = useRef<HTMLAudioElement | null>(null);

  // La touche : la prochaine pressée (Échap : rien ; Suppr : aucune).
  useEffect(() => {
    if (!waitKey) return;
    const key = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      setWaitKey(false);
      if (e.key === 'Escape') return;
      if (e.key === 'Backspace' || e.key === 'Delete') return set({ key: '' });
      const k = keyName(e);
      if (k) set({ key: k });
    };
    addEventListener('keydown', key, true);
    return () => removeEventListener('keydown', key, true);
  }, [waitKey]);

  // L'écoute, de son début à sa fin.
  const stop = () => {
    audio.current?.pause();
    audio.current = null;
    setHead(null);
  };
  useEffect(() => stop, []);
  const listen = () => {
    if (audio.current) return stop();
    if (!s) return;
    const a = new Audio(`/api/sounds/${s.id}/audio`);
    audio.current = a;
    a.currentTime = start / 1000;
    a.ontimeupdate = () => {
      const t = a.currentTime * 1000;
      if (t >= end) stop();
      else setHead(t);
    };
    a.onended = stop;
    void a.play().catch(stop);
  };

  const drag = (which: 'start' | 'end') => (e: RPointerEvent) => {
    if (!file) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    const move = (x: number) => {
      const r = ed.current!.getBoundingClientRect();
      const ms = Math.round((Math.min(1, Math.max(0, (x - r.left) / r.width)) * file) / 10) * 10;
      if (which === 'start') set({ startMs: Math.min(ms, end - 10) });
      else set({ endMs: ms >= file - 10 ? null : Math.max(ms, start + 10) });
    };
    const el = e.currentTarget as HTMLElement;
    const mv = (ev: PointerEvent) => move(ev.clientX);
    const up = () => {
      el.removeEventListener('pointermove', mv);
      el.removeEventListener('pointerup', up);
    };
    el.addEventListener('pointermove', mv);
    el.addEventListener('pointerup', up);
  };

  const save = async () => {
    if (!c.sound) return;
    try {
      await api('PUT', `/api/ui/pages/${page.id}/carts/${slot}`, { ...c, startMs: start, endMs: c.endMs === null ? null : end });
      onClose();
    } catch (e) {
      report(e);
    }
  };
  const remove = async () => {
    if (!(await confirmDialog({ title: `Retirer « ${c.name || s?.name || ''} » ?`, confirm: 'Retirer', danger: true }))) return;
    await call('DELETE', `/api/ui/pages/${page.id}/carts/${slot}`);
    onClose();
  };
  const pct = (ms: number) => (file ? (ms / file) * 100 : 0);
  const msOf = (v: string) => Math.min(60_000, Math.max(0, Math.round(Number(v) || 0)));
  const fadeIn = Math.min(c.fadeInMs, end - start);
  const fadeOut = Math.min(c.fadeOutMs, end - start);

  return (
    <Modal
      title={was ? c.name || s?.name || 'Cartouche' : 'Nouvelle cartouche'}
      wide
      onClose={onClose}
      onSubmit={() => void save()}
      footer={
        <div className="cd-foot">
          {was && (
            <button type="button" className="btn ghost" onClick={() => void remove()}>
              Retirer
            </button>
          )}
          <span className="sp" />
          <button type="button" className="btn" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="btn primary" disabled={!c.sound} onClick={() => void save()}>
            Enregistrer
          </button>
        </div>
      }
    >
      <div
        className="cd"
        onDragOver={(e) => e.dataTransfer.types.includes('Files') && e.preventDefault()}
        onDrop={(e) => {
          if (!e.dataTransfer.types.includes('Files')) return;
          e.preventDefault();
          e.stopPropagation();
          void take(e.dataTransfer.files);
        }}
      >
        <div className="row">
          <label>
            Nom
            <input className="in" value={c.name} placeholder={s?.name} maxLength={60} onChange={(e) => set({ name: e.target.value })} />
          </label>
          <label>
            Fichier
            <span className="pickf">
            <Dropdown
              value={c.sound}
              placeholder={busy ? 'Import…' : 'Choisir'}
              options={[...all].sort((a, b) => a.name.localeCompare(b.name, 'fr')).map((x) => ({ value: x.id, label: x.name, note: mmssd(x.durMs) }))}
              onChange={(v) => {
                stop();
                set({ sound: v, startMs: 0, endMs: null, name: c.name === s?.name ? '' : c.name });
              }}
            />
            <button type="button" className="btn" disabled={busy} onClick={() => pick.current?.click()}>
              Importer
            </button>
            <input ref={pick} type="file" hidden accept="audio/*,.wav,.mp3,.aac,.m4a,.flac,.ogg,.opus,.aif,.aiff,.mp2" onChange={(e) => { void take(e.target.files); e.target.value = ''; }} />
            </span>
          </label>
        </div>
        <div className="ed" ref={ed}>
          {s && <Wave peaks={s.peaks} bars={160} w={600} h={96} head={false} />}
          {s && (
            <>
              <svg viewBox="0 0 1000 100" preserveAspectRatio="none">
                <polyline
                  points={`${pct(start) * 10},100 ${pct(start + fadeIn) * 10},2 ${pct(end - fadeOut) * 10},2 ${pct(end) * 10},100`}
                  fill="none"
                  stroke="var(--text-2)"
                  strokeWidth={1.5}
                  vectorEffect="non-scaling-stroke"
                />
              </svg>
              <div className="out" style={{ left: 0, width: `${pct(start)}%` }} />
              <div className="out" style={{ left: `${pct(end)}%`, right: 0 }} />
              {head !== null && <div className="head" style={{ left: `${pct(head)}%` }} />}
              <div className="h" style={{ left: `${pct(start)}%` }} onPointerDown={drag('start')} />
              <div className="h" style={{ left: `${pct(end)}%` }} onPointerDown={drag('end')} />
            </>
          )}
        </div>
        <div className="times">
          <button type="button" className="ib2" disabled={!s} title="Écouter" onClick={listen}>
            {head !== null ? <Stop /> : <Play />}
          </button>
          <span>
            Début <b>{mmssd(start)}</b>
          </span>
          <span>
            Fin <b>{mmssd(end)}</b>
          </span>
          <span>
            Durée <b>{mmssd(end - start)}</b>
          </span>
        </div>
        <div className="row">
          <label>
            Fondu entrée (ms)
            <input className="in n" type="number" min={0} max={60000} step={10} value={c.fadeInMs} onChange={(e) => set({ fadeInMs: msOf(e.target.value) })} />
          </label>
          <label>
            Fondu sortie (ms)
            <input className="in n" type="number" min={0} max={60000} step={10} value={c.fadeOutMs} onChange={(e) => set({ fadeOutMs: msOf(e.target.value) })} />
          </label>
        </div>
        <div className="row">
          <label>
            Gain (dB)
            <span className="pickf">
              <input className="in n" type="number" min={-60} max={12} step={0.5} value={c.levelDb} onChange={(e) => set({ levelDb: Number(e.target.value) || 0 })} />
              <button type="button" className="btn" disabled={!s || autoGain(s) === null} title="Ramener à −23 LUFS" onClick={() => s && set({ levelDb: autoGain(s) ?? 0 })}>
                Auto
              </button>
            </span>
          </label>
          <label>
            Clic pendant la lecture
            <div className="segmented" style={{ alignSelf: 'flex-start' }}>
              {CLICKS.map(([v, label]) => (
                <button key={v} type="button" className={c.click === v ? 'on' : ''} onClick={() => set({ click: v })}>
                  {label}
                </button>
              ))}
            </div>
          </label>
        </div>
        <div className="row">
          <label>
            À la fin
            <div className="segmented" style={{ alignSelf: 'flex-start' }}>
              {(['stop', 'loop'] as End[]).map((v) => (
                <button key={v} type="button" className={c.end === v ? 'on' : ''} onClick={() => set({ end: v })}>
                  {v.toUpperCase()}
                </button>
              ))}
            </div>
          </label>
          <label>
            Puis lancer
            <Dropdown value={c.then} disabled={c.end === 'loop'} options={chains} onChange={(v) => set({ then: v })} />
          </label>
        </div>
        <div className="row">
          <label>
            Touche
            <div className="keyb">
              <button type="button" className={`btn${waitKey ? ' wait' : ''}`} onClick={() => setWaitKey(true)}>
                {waitKey ? '…' : c.key === 'auto' ? 'Auto' : c.key || '—'}
              </button>
            </div>
          </label>
          <label>
            Groupe
            <Dropdown value={groups.some((g) => g.id === c.group) ? c.group! : ''} options={[{ value: '', label: 'Aucun' }, ...groups.map((g) => ({ value: g.id, label: g.name }))]} onChange={(group) => set({ group })} />
          </label>
        </div>
        <div className="row">
          <label>
            Couleur
            <div className="sw">
              {Object.entries(COLORS).map(([k, v]) => (
                <button key={k} type="button" className={(c.color || 'b') === k ? 'on' : ''} style={{ ['--c' as string]: v }} aria-label={k} onClick={() => set({ color: k })} />
              ))}
            </div>
          </label>
        </div>
      </div>
    </Modal>
  );
}
