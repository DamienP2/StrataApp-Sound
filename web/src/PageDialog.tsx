// Une page : son nom, sa régie (ou toutes).
import { useState } from 'react';
import { Dropdown, Modal } from '@strata/ui';
import type { Page } from './types';

export function PageDialog({ page, rooms, onClose }: { page?: Page; rooms: string[]; onClose: () => void }) {
  const [name, setName] = useState(page?.name ?? '');
  const [room, setRoom] = useState(page?.room ?? '');
  return (
    <Modal
      title={page ? page.name : 'Nouvelle page'}
      onClose={onClose}
      footer={
        <div className="cd-foot">
          <span className="sp" />
          <button type="button" className="btn" onClick={onClose}>
            Annuler
          </button>
          <button type="button" className="btn primary" disabled={!name.trim()} onClick={onClose}>
            {page ? 'Enregistrer' : 'Créer'}
          </button>
        </div>
      }
    >
      <div className="pgd">
          <label>
            Nom
            <input className="in" value={name} maxLength={40} autoFocus onChange={(e) => setName(e.target.value)} />
          </label>
          <label>
            Régie
            <Dropdown value={room} options={[{ value: '', label: 'Toutes' }, ...rooms.map((r) => ({ value: r, label: r }))]} onChange={setRoom} />
          </label>
      </div>
    </Modal>
  );
}
