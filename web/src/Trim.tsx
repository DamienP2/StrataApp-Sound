// Le début et la fin d'une cartouche sur sa forme d'onde : une loupe (molette, − et +), et dessous
// le son entier, avec la partie montrée, à déplacer.
import { useEffect, useRef, useState, type PointerEvent as RPointerEvent } from 'react';
import { ZoomIn, ZoomOut } from 'lucide-react';
import { api } from './api';
import { Play, Stop } from './icons';
import { cs, parseTime } from './util';
import { Wave } from './Wave';
import type { Sound } from './types';

/** La partie montrée au plus près (ms). */
const NEAR = 250;

export function Trim({ s, start, end, fadeIn, fadeOut, head, onStart, onEnd, onListen }: { s?: Sound; start: number; end: number; fadeIn: number; fadeOut: number; head: number | null; onStart: (ms: number) => void; onEnd: (ms: number) => void; onListen: () => void }) {
  const file = s?.durMs ?? 0;
  const [view, setView] = useState<[number, number]>([0, file]);
  const [from, to] = view;
  useEffect(() => setView([0, file]), [s?.id, file]);
  const ed = useRef<HTMLDivElement>(null);
  const last = useRef<'start' | 'end'>('start');
  const zoomed = to - from < file;

  const show = (a: number, w: number) => {
    const x = Math.min(file - w, Math.max(0, a));
    setView([x, x + w]);
  };
  /** Rapproche (k < 1) ou éloigne, autour d'un instant. */
  const zoom = (k: number, at: number) => {
    const w = Math.min(file, Math.max(Math.min(NEAR, file), (to - from) * k));
    show(at - ((at - from) / (to - from || 1)) * w, w);
  };
  // Par les boutons : autour du dernier bord réglé.
  const step = (k: number) => {
    const at = last.current === 'start' ? start : end;
    const w = Math.min(file, Math.max(Math.min(NEAR, file), (to - from) * k));
    show(at - w / 2, w);
  };
  const wheel = useRef(zoom);
  wheel.current = zoom;
  const viewed = useRef(view);
  viewed.current = view;
  useEffect(() => {
    const el = ed.current;
    if (!el || !file) return;
    const on = (e: WheelEvent) => {
      e.preventDefault();
      const r = el.getBoundingClientRect();
      const [a, b] = viewed.current;
      if (Math.abs(e.deltaX) > Math.abs(e.deltaY)) show(a + (e.deltaX / r.width) * (b - a), b - a);
      else {
        // Tout près d'un bord : autour de lui (le début ou la fin du son reste en vue).
        const x = (e.clientX - r.left) / r.width;
        wheel.current(Math.exp(e.deltaY / 400), a + (x < 0.04 ? 0 : x > 0.96 ? 1 : x) * (b - a));
      }
    };
    el.addEventListener('wheel', on, { passive: false });
    return () => el.removeEventListener('wheel', on);
  }, [file]);

  // Le détail de la partie montrée, demandé au serveur ; en attendant, celui du son entier.
  const [fine, setFine] = useState<{ from: number; to: number; peaks: number[] } | null>(null);
  useEffect(() => {
    setFine(null);
    if (!s || !zoomed) return;
    let off = false;
    const id = setTimeout(() => {
      api<{ peaks: number[] }>('GET', `/api/sounds/${s.id}/peaks?from=${Math.round(from)}&to=${Math.round(to)}`).then(
        (r) => !off && setFine({ from, to, peaks: r.peaks }),
        () => {},
      );
    }, 60);
    return () => {
      off = true;
      clearTimeout(id);
    };
  }, [s?.id, from, to, zoomed]);

  const drag = (what: 'start' | 'end' | 'view') => (e: RPointerEvent) => {
    if (!file) return;
    e.preventDefault();
    e.stopPropagation();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const r = (what === 'view' ? el.parentElement! : ed.current!).getBoundingClientRect();
    const x0 = e.clientX;
    const mv = (ev: PointerEvent) => {
      if (what === 'view') return show(from + ((ev.clientX - x0) / r.width) * file, to - from);
      last.current = what;
      const ms = Math.round(Math.min(file, Math.max(0, from + ((ev.clientX - r.left) / r.width) * (to - from))) / 10) * 10;
      (what === 'start' ? onStart : onEnd)(ms);
    };
    const up = () => {
      el.removeEventListener('pointermove', mv);
      el.removeEventListener('pointerup', up);
    };
    el.addEventListener('pointermove', mv);
    el.addEventListener('pointerup', up);
  };
  const x = (ms: number) => ((ms - from) / (to - from || 1)) * 100;
  const all = (ms: number) => (file ? (ms / file) * 100 : 0);
  const top = s ? Math.max(1, ...s.peaks) : 1;
  const inside = (ms: number) => ms >= from && ms <= to;
  return (
    <>
      <div className="ed" ref={ed}>
        {s && (
          <>
            <Wave peaks={fine?.peaks ?? s.peaks} top={top} bars={fine ? 240 : 160} from={fine ? 0 : from / file} to={fine ? 1 : to / file} w={600} h={96} head={false} />
            <svg viewBox="0 0 1000 100" preserveAspectRatio="none">
              <polyline points={`${x(start) * 10},100 ${x(start + fadeIn) * 10},2 ${x(end - fadeOut) * 10},2 ${x(end) * 10},100`} fill="none" stroke="var(--text-2)" strokeWidth={1.5} vectorEffect="non-scaling-stroke" />
            </svg>
            <div className="out" style={{ left: 0, width: `${Math.min(100, Math.max(0, x(start)))}%` }} />
            <div className="out" style={{ left: `${Math.min(100, Math.max(0, x(end)))}%`, right: 0 }} />
            {head !== null && inside(head) && <div className="head" style={{ left: `${x(head)}%` }} />}
            {inside(start) && <div className="h" style={{ left: `${x(start)}%` }} onPointerDown={drag('start')} />}
            {inside(end) && <div className="h" style={{ left: `${x(end)}%` }} onPointerDown={drag('end')} />}
          </>
        )}
      </div>
      <div className="over">
        {s && (
          <>
            <Wave peaks={s.peaks} bars={200} w={600} h={22} head={false} />
            <div className="out" style={{ left: 0, width: `${all(start)}%` }} />
            <div className="out" style={{ left: `${all(end)}%`, right: 0 }} />
            {zoomed && <div className="win" style={{ left: `${all(from)}%`, width: `${all(to - from)}%` }} onPointerDown={drag('view')} />}
          </>
        )}
      </div>
      <div className="times">
        <button type="button" className="ib2" disabled={!s} title="Écouter" onClick={onListen}>
          {head !== null ? <Stop /> : <Play />}
        </button>
        <Time label="Début" ms={start} onChange={(v) => { last.current = 'start'; onStart(v); }} />
        <Time label="Fin" ms={end} onChange={(v) => { last.current = 'end'; onEnd(v); }} />
        <span>
          Durée <b>{cs(end - start)}</b>
        </span>
        <span className="sp" />
        <button type="button" className="ib2" disabled={!zoomed} title="Éloigner" aria-label="Éloigner" onClick={() => step(2)}>
          <ZoomOut size={15} />
        </button>
        <button type="button" className="ib2" disabled={!file || to - from <= NEAR} title="Rapprocher" aria-label="Rapprocher" onClick={() => step(0.5)}>
          <ZoomIn size={15} />
        </button>
      </div>
    </>
  );
}

/** Un instant, à taper ; ↑ et ↓ : 10 ms (Maj : 100 ms). */
function Time({ label, ms, onChange }: { label: string; ms: number; onChange: (ms: number) => void }) {
  const [text, setText] = useState<string | null>(null);
  const done = () => {
    const v = text === null ? null : parseTime(text);
    if (v !== null) onChange(v);
    setText(null);
  };
  return (
    <label>
      {label}
      <input
        className="in"
        value={text ?? cs(ms)}
        onFocus={(e) => e.target.select()}
        onChange={(e) => setText(e.target.value)}
        onBlur={done}
        onKeyDown={(e) => {
          if (e.key === 'Enter') {
            e.preventDefault();
            done();
          }
          const by = e.key === 'ArrowUp' ? 1 : e.key === 'ArrowDown' ? -1 : 0;
          if (!by) return;
          e.preventDefault();
          setText(null);
          onChange(Math.max(0, ms + by * (e.shiftKey ? 100 : 10)));
        }}
      />
    </label>
  );
}
