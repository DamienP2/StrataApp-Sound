// La lecture et la sortie d'une régie : les cartouches qui jouent (compte à rebours, rouge à la
// fin ; boucle, fondu, pause, fader, stop), la sortie (superposer ou une à la fois, les
// vumètres, LUFS, dBTP (rouge : le limiteur travaille), master ; sa destination se règle dans le Core), puis Fondu tout et Stop
// tout.
import { VU_LED } from '@strata/ui';
import { call } from './api';
import { Fader } from './Fader';
import { Fade, Loop, Pause, Play, Stop } from './icons';
import { color, mmss, num } from './util';
import { Wave } from './Wave';
import type { Room, Sound } from './types';

/** La place d'un niveau sur l'échelle (0, −9, −20, −40, −60 à intervalles égaux). */
const MARKS = [0, -9, -20, -40, -60];
export function vuPos(db: number) {
  if (db >= 0) return 1;
  if (db <= -60) return 0;
  for (let i = 0; i < 4; i++) {
    const [a, b] = [MARKS[i], MARKS[i + 1]];
    if (db >= b) return 1 - (i + (a - db) / (a - b)) / 4;
  }
  return 0;
}

/** `air` : commander les cartouches ; `all` : tout couper, tout fondre ; `level` : le master, le mode. */
export function Side({ room, air, all, level, sounds }: { room?: Room; air: boolean; all: boolean; level: boolean; sounds: Map<string, Sound> }) {
  const base = room ? `/api/rooms/${encodeURIComponent(room.room)}` : '';
  const decks = room?.decks ?? [];
  const conf = room?.conf;
  const deckCmd = (id: number, body: object) => call('POST', `${base}/decks/${id}`, body);
  return (
    <aside className="right">
      <div className="ins decks">
        <header>
          En lecture<span>{decks.length || ''}</span>
        </header>
        <div className="ib">
          {decks.map((d) => {
            const s = sounds.get(d.sound);
            const left = d.durMs - d.posMs;
            const file = d.fileMs || 1;
            return (
              <div key={d.id} className="deck" style={{ ['--c' as string]: color(d.color) }}>
                <div className="r1">
                  <span className="dot" />
                  <b>{d.name}</b>
                  {!!d.duckDb && <span className="tag">{num(d.duckDb, 0)} dB</span>}
                  <span className={`t${left < 10_000 && !d.loop ? ' end' : ''}`}>−{mmss(left, true)}</span>
                </div>
                <div className="wave">{s && <Wave peaks={s.peaks} bars={90} from={d.startMs / file} to={(d.startMs + d.durMs) / file} progress={d.durMs ? d.posMs / d.durMs : 0} color={color(d.color)} />}</div>
                <div className="r2">
                  <button type="button" className={`ib2${d.loop ? ' on' : ''}`} disabled={!air} title="Boucle" onClick={() => deckCmd(d.id, { cmd: 'loop', on: !d.loop })}>
                    <Loop />
                  </button>
                  <button type="button" className={`ib2${d.fading ? ' on' : ''}`} disabled={!air || d.fading} title="Fondu" onClick={() => deckCmd(d.id, { cmd: 'fade' })}>
                    <Fade />
                  </button>
                  <button type="button" className={`ib2${d.paused ? ' on' : ''}`} disabled={!air} title={d.paused ? 'Reprendre' : 'Pause'} onClick={() => deckCmd(d.id, { cmd: 'pause', on: !d.paused })}>
                    {d.paused ? <Play /> : <Pause />}
                  </button>
                  <Fader db={d.faderDb} disabled={!air} onChange={(db) => void deckCmd(d.id, { cmd: 'fader', db })} />
                  <button type="button" className="ib2 stop" disabled={!air} title="Stop" onClick={() => deckCmd(d.id, { cmd: 'stop' })}>
                    <Stop />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      </div>
      <div className="ins">
        <header>Sortie</header>
        <div className="ib">
          <div className="kv">
            <span>Lecture</span>
            <div className="segmented" style={{ justifySelf: 'start' }}>
              {(
                [
                  ['overlay', 'Superposer'],
                  ['single', 'Une à la fois'],
                ] as const
              ).map(([m, label]) => (
                <button key={m} type="button" className={conf?.mode === m ? 'on' : ''} disabled={!level} onClick={() => void call('PUT', base, { mode: m })}>
                  {label}
                </button>
              ))}
            </div>
          </div>
          <div className="bus">
            <div style={{ display: 'flex', gap: 6 }}>
              <div className="scale">
                {MARKS.map((m) => (
                  <span key={m}>{m ? `−${-m}` : '0'}</span>
                ))}
              </div>
              <div className="vu">
                {[0, 1].map((c) => (
                  <div key={c} className="ch">
                    <i style={{ background: VU_LED, clipPath: `inset(${(1 - vuPos(room?.peak[c] ?? -120)) * 100}% 0 0 0)` }} />
                    {(room?.hold[c] ?? -120) > -60 && <b style={{ bottom: `${vuPos(room!.hold[c]) * 100}%` }} />}
                  </div>
                ))}
              </div>
            </div>
            <div className="mstr">
              <div className="lufs">
                <div>
                  <b>{room?.lufs != null ? num(room.lufs) : '−∞'}</b>
                  <span>LUFS</span>
                </div>
                <div>
                  <b className={room?.tp != null && room.tp > -1.05 ? 'hot' : ''}>{room?.tp != null ? num(room.tp) : '−∞'}</b>
                  <span>dBTP</span>
                </div>
              </div>
              {!!room && room.holes + room.late > 0 && (
                <div className="flu">
                  {[room.holes ? `${room.holes} trous` : '', room.late ? `${room.late} retards` : ''].filter(Boolean).join(' · ')}
                </div>
              )}
              <div className="master">
                <span>Master</span>
                <Fader db={conf?.masterDb ?? 0} disabled={!level} onChange={(db) => void call('PUT', base, { masterDb: db })} />
              </div>
            </div>
          </div>
        </div>
      </div>
      <div className="foot">
        <button type="button" className="btn" disabled={!all || !decks.length} onClick={() => void call('POST', `${base}/all`, { cmd: 'fade' })}>
          Fondu tout
        </button>
        <button type="button" className="btn danger" disabled={!all || !decks.length} onClick={() => void call('POST', `${base}/all`, { cmd: 'stop' })}>
          Stop tout
        </button>
      </div>
    </aside>
  );
}
