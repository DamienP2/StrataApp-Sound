// Une page : son nom, sa régie (ou toutes).
import { useRef, useState } from 'react';
import { Upload } from 'lucide-react';
import { Dropdown, Modal } from '@strata/ui';
import { api, report, send } from './api';
import type { Page } from './types';

export function PageDialog({ page, rooms, onDone, onClose }: { page?: Page; rooms: string[]; onDone: (p: Page) => void; onClose: () => void }) {
  const [name, setName] = useState(page?.name ?? '');
  const [room, setRoom] = useState(rooms.includes(page?.room ?? '') ? page!.room! : '');
  const [busy, setBusy] = useState(false);
  const save = async () => {
    if (!name.trim() || busy) return;
    setBusy(true);
    try {
      onDone(await api<Page>(page ? 'PUT' : 'POST', `/api/ui/pages${page ? `/${page.id}` : ''}`, { name, room }));
      onClose();
    } catch (e) {
      report(e);
      setBusy(false);
    }
  };
  // Une page exportée ; sans nom tapé ici, elle garde le sien.
  const file = useRef<HTMLInputElement>(null);
  const [part, setPart] = useState<number | null>(null);
  const load = async (f?: File) => {
    if (!f) return;
    setBusy(true);
    setPart(0);
    try {
      onDone(await send<Page>(`/api/ui/pages/import?${new URLSearchParams({ name, room })}`, f, setPart));
      onClose();
    } catch (e) {
      report(e);
      setBusy(false);
      setPart(null);
    }
  };
  return (
    <Modal
      title={page ? page.name : 'Nouvelle page'}
      onClose={onClose}
      footer={
        <div className="cd-foot">
          {!page && (
            <button type="button" className="btn ghost" disabled={busy} onClick={() => file.current?.click()}>
              <Upload size={14} />
              {part === null ? 'Importer' : `${Math.round(part * 100)} %`}
            </button>
          )}
          {!page && (
            <input
              ref={file}
              type="file"
              hidden
              accept=".strata-page"
              onChange={(e) => {
                void load(e.target.files?.[0]);
                e.target.value = '';
              }}
            />
          )}
          <span className="sp" />
          <button type="button" className="btn" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="btn primary" disabled={!name.trim() || busy} onClick={() => void save()}>
            {page ? 'Enregistrer' : 'Créer'}
          </button>
        </div>
      }
    >
      <div className="pgd">
          <label>
            Nom
            <input className="in" value={name} maxLength={40} autoFocus onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && void save()} />
          </label>
          <label>
            Régie
            <Dropdown value={room} options={[{ value: '', label: 'Toutes' }, ...rooms.map((r) => ({ value: r, label: r }))]} onChange={setRoom} />
          </label>
      </div>
    </Modal>
  );
}
