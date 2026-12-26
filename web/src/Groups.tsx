// Les groupes de cartouches : une à la fois dans le groupe, baissées pendant que les autres jouent.
import { useState } from 'react';
import { Plus, Trash2 } from 'lucide-react';
import { Dropdown, Modal, Switch } from '@strata/ui';
import { api, report } from './api';
import { num } from './util';
import type { Group } from './types';

const DUCK = [0, -6, -12, -18, -24].map((d) => ({ value: String(d), label: d ? `${num(d, 0)} dB` : 'Non' }));

export function GroupsDialog({ groups, onClose }: { groups: Group[]; onClose: () => void }) {
  const [l, setL] = useState(groups);
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      await api('PUT', '/api/ui/groups', l);
      onClose();
    } catch (e) {
      report(e);
      setBusy(false);
    }
  };
  const set = (i: number, v: Partial<Group>) => setL((x) => x.map((g, k) => (k === i ? { ...g, ...v } : g)));
  return (
    <Modal
      title="Groupes"
      onClose={onClose}
      footer={
        <div className="cd-foot">
          <button type="button" className="btn ghost" onClick={() => setL([...l, { id: '', name: '', single: true, duckDb: 0 }])}>
            <Plus size={14} />
            Groupe
          </button>
          <span className="sp" />
          <button type="button" className="btn" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="btn primary" disabled={busy || l.some((g) => !g.name.trim())} onClick={() => void save()}>
            Enregistrer
          </button>
        </div>
      }
    >
      <div className="grp">
        <span className="th">Nom</span>
        <span className="th">Une à la fois</span>
        <span className="th">Ducking</span>
        <span />
        {l.map((g, i) => (
          <div key={i} className="gr">
            <input className="in" value={g.name} autoFocus={!g.id} maxLength={30} onChange={(e) => set(i, { name: e.target.value })} />
            <Switch checked={g.single} onChange={(single) => set(i, { single })} />
            <Dropdown value={String(g.duckDb)} options={DUCK} onChange={(v) => set(i, { duckDb: Number(v) })} />
            <button type="button" className="ib2" title="Supprimer" onClick={() => setL(l.filter((_, k) => k !== i))}>
              <Trash2 size={14} />
            </button>
          </div>
        ))}
      </div>
    </Modal>
  );
}
