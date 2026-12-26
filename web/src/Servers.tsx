// Importer des sons : les serveurs de fichiers permis à Sound (leurs dossiers, une recherche), ou
// ce poste (l'explorateur, un glisser-déposer).
import { useEffect, useRef, useState } from 'react';
import { Check, ChevronRight, Folder, Music, Upload } from 'lucide-react';
import { Dropdown, Modal } from '@strata/ui';
import { api, report } from './api';
import { soundFiles } from './uploads';

interface Server {
  id: string;
  name: string;
}
interface Entry {
  name: string;
  dir: boolean;
  size?: number;
}
const mo = (n?: number) => (n ? `${(n / 1e6).toFixed(1).replace('.', ',')} Mo` : '');

const ACCEPT = 'audio/*,.wav,.mp3,.aac,.m4a,.flac,.ogg,.opus,.aif,.aiff,.mp2';

/** Importer : la fenêtre des serveurs, ou, si aucun n'est permis, l'explorateur du poste. `ui` se
 *  met hors de toute autre fenêtre. */
export function useImporter({ one, onFiles, onTake }: { one?: boolean; onFiles: (f: File[]) => void; onTake: (server: string, dir: string, names: string[]) => void }) {
  const [servers, setServers] = useState<Server[]>([]);
  const [open, setOpen] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  const ask = () =>
    api<{ servers: Server[] }>('GET', '/api/ui/files').then(
      (r) => setServers(r.servers),
      () => {},
    );
  useEffect(() => void ask(), []);
  return {
    start: () => {
      if (servers.length) setOpen(true);
      else {
        input.current?.click();
        void ask();
      }
    },
    ui: (
      <>
        <input
          ref={input}
          type="file"
          multiple={!one}
          hidden
          accept={ACCEPT}
          onChange={(e) => {
            const f = soundFiles(e.target.files);
            e.target.value = '';
            if (f.length) onFiles(one ? f.slice(0, 1) : f);
          }}
        />
        {open && <ServersDialog servers={servers} one={one} onFiles={onFiles} onTake={onTake} onClose={() => setOpen(false)} />}
      </>
    ),
  };
}

function ServersDialog({ servers, one, onFiles, onTake, onClose }: { servers: Server[]; one?: boolean; onFiles: (f: File[]) => void; onTake: (server: string, dir: string, names: string[]) => void; onClose: () => void }) {
  const [server, setServer] = useState(servers[0]?.id ?? '');
  const [dir, setDir] = useState<string[]>([]);
  const [list, setList] = useState<Entry[] | null>(null);
  const [q, setQ] = useState('');
  const [on, setOn] = useState<string[]>([]);
  const [over, setOver] = useState(false);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    let off = false;
    setList(null);
    setOn([]);
    api<{ entries: Entry[] }>('GET', `/api/ui/files/${encodeURIComponent(server)}?dir=${encodeURIComponent(dir.join('/'))}`).then(
      (r) => !off && setList(r.entries),
      (e) => {
        if (off) return;
        report(e);
        setList([]);
      },
    );
    return () => {
      off = true;
    };
  }, [server, dir.join('/')]);
  const go = (d: string[]) => {
    setQ('');
    setDir(d);
  };
  const local = (l: FileList | null) => {
    const f = soundFiles(l);
    if (!f.length) return;
    onFiles(one ? f.slice(0, 1) : f);
    onClose();
  };
  const shown = (list ?? []).filter((e) => e.name.toLowerCase().includes(q.toLowerCase())).sort((a, b) => Number(b.dir) - Number(a.dir) || a.name.localeCompare(b.name, 'fr', { numeric: true }));
  const take = () => {
    if (!on.length) return;
    onTake(server, dir.join('/'), on);
    onClose();
  };
  return (
    <Modal
      title="Importer"
      wide
      onClose={onClose}
      onSubmit={take}
      footer={
        <div className="cd-foot">
          <button type="button" className="btn ghost" onClick={() => input.current?.click()}>
            <Upload size={14} />
            Depuis ce poste
          </button>
          <input ref={input} type="file" multiple={!one} hidden accept={ACCEPT} onChange={(e) => local(e.target.files)} />
          <span className="sp" />
          <button type="button" className="btn" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="btn primary" disabled={!on.length} onClick={take}>
            Importer{on.length > 1 ? ` (${on.length})` : ''}
          </button>
        </div>
      }
    >
      <div
        className="srv"
        onDragOver={(e) => {
          if (!e.dataTransfer.types.includes('Files')) return;
          e.preventDefault();
          setOver(true);
        }}
        onDragLeave={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && setOver(false)}
        onDrop={(e) => {
          setOver(false);
          if (!e.dataTransfer.types.includes('Files')) return;
          e.preventDefault();
          e.stopPropagation();
          local(e.dataTransfer.files);
        }}
      >
        <div className="tb">
          <Dropdown
            value={server}
            options={servers.map((s) => ({ value: s.id, label: s.name }))}
            onChange={(v) => {
              setServer(v);
              go([]);
            }}
          />
          <nav>
            <button type="button" className={dir.length ? '' : 'on'} onClick={() => go([])}>
              /
            </button>
            {dir.map((d, i) => (
              <span key={i}>
                <ChevronRight size={13} />
                <button type="button" className={i === dir.length - 1 ? 'on' : ''} onClick={() => go(dir.slice(0, i + 1))}>
                  {d}
                </button>
              </span>
            ))}
          </nav>
          <input className="search" type="search" placeholder="Rechercher" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <div className={`ls${over ? ' over' : ''}`}>
          {shown.map((e) =>
            e.dir ? (
              <button key={e.name} type="button" className="dir" onClick={() => go([...dir, e.name])}>
                <Folder size={15} />
                <span>{e.name}</span>
              </button>
            ) : (
              <button key={e.name} type="button" className={on.includes(e.name) ? 'on' : ''} aria-pressed={on.includes(e.name)} onClick={() => setOn((l) => (l.includes(e.name) ? l.filter((x) => x !== e.name) : one ? [e.name] : [...l, e.name]))}>
                {on.includes(e.name) ? <Check size={15} /> : <Music size={15} />}
                <span>{e.name}</span>
                <small>{mo(e.size)}</small>
              </button>
            ),
          )}
          {list && !shown.length && <p>{q ? 'Aucun son' : 'Dossier vide'}</p>}
        </div>
      </div>
    </Modal>
  );
}
