// Le journal de diffusion : ce qui est passé à l'antenne (l'heure, la cartouche, ce qu'elle a joué,
// la régie, le poste et la personne), sur un jour, une semaine ou un mois ; exporté en CSV.
import { useEffect, useMemo, useState } from 'react';
import { api, report } from './api';
import { mmssd } from './util';
import type { Entry, Me } from './types';

const SPANS = [
  [1, 'Aujourd’hui'],
  [7, '7 jours'],
  [30, '30 jours'],
] as const;

const BY: Record<string, string> = { ui: '', api: 'API', osc: 'OSC', chain: 'Enchaînement' };

export function Journal({ me }: { me: Me }) {
  const [days, setDays] = useState<number>(1);
  const [list, setList] = useState<Entry[]>([]);
  const fmt = useMemo(() => {
    const o: Intl.DateTimeFormatOptions = { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false };
    try {
      return new Intl.DateTimeFormat('fr-FR', { ...o, timeZone: me.timezone ?? undefined });
    } catch {
      return new Intl.DateTimeFormat('fr-FR', o);
    }
  }, [me.timezone]);
  useEffect(() => {
    const load = () => {
      // Depuis minuit (heure de ce navigateur) il y a `days - 1` jours.
      const from = new Date();
      from.setHours(0, 0, 0, 0);
      from.setDate(from.getDate() - (days - 1));
      api<{ entries: Entry[] }>('GET', `/api/journal?from=${from.getTime()}&limit=20000`)
        .then((v) => setList(v.entries))
        .catch(report);
    };
    load();
    const id = setInterval(load, 5000);
    return () => clearInterval(id);
  }, [days]);
  const when = (at: number) => {
    const p = Object.fromEntries(fmt.formatToParts(new Date(at)).map((x) => [x.type, x.value]));
    return [`${p.day}/${p.month}/${p.year}`, `${p.hour}:${p.minute}:${p.second}`];
  };
  const csv = () => {
    const cell = (v: string) => (/[";\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v);
    const rows = [['Date', 'Heure', 'Cartouche', 'Page', 'Durée', 'Régie', 'Poste', 'Personne', 'Par']];
    for (const e of [...list].reverse()) rows.push([...when(e.at), e.name, e.pageName, mmssd(e.durMs), e.room, e.station, e.user, BY[e.by] || 'Interface']);
    const blob = new Blob(['﻿' + rows.map((r) => r.map(cell).join(';')).join('\r\n') + '\r\n'], { type: 'text/csv;charset=utf-8' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `journal-sound-${new Date().toISOString().slice(0, 10)}.csv`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  };
  return (
    <main className="center log">
      <div className="ph">
        <div>
          <h1>Journal</h1>
          <p>
            {list.length} diffusion{list.length > 1 ? 's' : ''}
          </p>
        </div>
        <div className="sp" />
        <div className="segmented">
          {SPANS.map(([v, label]) => (
            <button key={v} type="button" className={days === v ? 'on' : ''} onClick={() => setDays(v)}>
              {label}
            </button>
          ))}
        </div>
        <button type="button" className="btn" disabled={!list.length} onClick={csv}>
          CSV
        </button>
      </div>
      <div className="tbl">
        <table>
          <thead>
            <tr>
              <th>Heure</th>
              <th>Cartouche</th>
              <th>Page</th>
              <th>Durée</th>
              <th>Régie</th>
              <th>Poste</th>
              <th>Personne</th>
            </tr>
          </thead>
          <tbody>
            {list.map((e, i) => {
              const [d, t] = when(e.at);
              return (
                <tr key={`${e.at}-${i}`}>
                  <td className="mono">
                    {days > 1 && <span className="dim">{d} </span>}
                    {t}
                  </td>
                  <td>{e.name}</td>
                  <td className="dim">{e.pageName}</td>
                  <td className="mono">{mmssd(e.durMs)}</td>
                  <td>{e.room}</td>
                  <td>{e.station}</td>
                  <td>
                    {e.user}
                    {BY[e.by] && <span className="by">{BY[e.by]}</span>}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>
    </main>
  );
}
