// Un fader horizontal en dB (0 dB aux quatre cinquièmes, +6 dB au bout) : glissé au pointeur, la
// valeur envoyée au fil du geste (20 fois par seconde au plus), double clic : 0 dB.
import { useEffect, useRef, useState } from 'react';
import { dbText, dbToPos, posToDb } from './util';

export function Fader({ db, onChange, disabled }: { db: number; onChange: (db: number) => void; disabled?: boolean }) {
  const el = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<number | null>(null);
  const last = useRef(0);
  const pending = useRef<number | null>(null);
  const active = useRef(false);
  useEffect(() => {
    if (drag === null) return;
    const id = setInterval(() => {
      if (pending.current !== null) {
        onChange(pending.current);
        pending.current = null;
      }
    }, 50);
    return () => clearInterval(id);
  }, [drag !== null]);
  const at = (x: number) => {
    const r = el.current!.getBoundingClientRect();
    const v = Math.round(posToDb(Math.min(1, Math.max(0, (x - r.left) / r.width))) * 2) / 2;
    setDrag(v);
    const now = performance.now();
    if (now - last.current > 50) {
      last.current = now;
      onChange(v);
    } else pending.current = v;
  };
  const v = drag ?? db;
  return (
    <>
      <div
        ref={el}
        className={`fd${disabled ? ' off' : ''}`}
        onPointerDown={(e) => {
          if (disabled) return;
          e.currentTarget.setPointerCapture(e.pointerId);
          active.current = true;
          at(e.clientX);
        }}
        onPointerMove={(e) => active.current && at(e.clientX)}
        onPointerUp={() => {
          if (!active.current) return;
          active.current = false;
          if (pending.current !== null) onChange(pending.current);
          pending.current = null;
          // Le temps que le serveur dise la nouvelle valeur.
          setTimeout(() => setDrag(null), 300);
        }}
        onDoubleClick={() => !disabled && onChange(0)}
      >
        <i style={{ width: `${dbToPos(v) * 100}%` }} />
      </div>
      <span className="db">{dbText(v)}</span>
    </>
  );
}
