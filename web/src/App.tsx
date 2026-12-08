// La coquille de Sound : la barre du haut (Cartouchier / Bibliothèque, la régie, l'heure, la
// liaison, l'utilisateur), les pages ou la bibliothèque à gauche, la grille au centre, la lecture
// et la sortie de la régie à droite. Chaque touche lance sa cartouche de la page montrée.
import { useEffect, useMemo, useRef, useState, type MouseEvent } from 'react';
import { StatusPill, TopBar, UserMenu, openContextMenu, setTheme, toast, useLang, type ThemePref } from '@strata/ui';
import { api, call, report } from './api';
import { CartDialog } from './CartDialog';
import { Grid } from './Grid';
import { Chevron, Grid as GridIcon, Monitor, Music, Pencil } from './icons';
import { connect, useLive } from './live';
import { LibraryNav, PagesNav } from './Nav';
import { sendFiles, soundFiles } from './uploads';
import { Side } from './Side';
import { keyName } from './util';
import type { Dest, Me } from './types';

const LAYOUTS = [
  ['6x4', '6 × 4'],
  ['8x5', '8 × 5'],
  ['4x3', '4 × 3'],
] as const;

/** Un choix gardé dans le navigateur. */
function kept(key: string): string | null {
  try {
    return localStorage.getItem(`sound.${key}`);
  } catch {
    return null;
  }
}

function keep(key: string, v: string) {
  try {
    localStorage.setItem(`sound.${key}`, v);
  } catch {
    /* rien à garder */
  }
}

/** L'heure du serveur, dans son fuseau. */
function Clock({ me }: { me: Me }) {
  const offset = useMemo(() => me.now - Date.now(), [me.now]);
  const fmt = useMemo(() => {
    try {
      return new Intl.DateTimeFormat('fr-FR', { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false, timeZone: me.timezone ?? undefined });
    } catch {
      return new Intl.DateTimeFormat('fr-FR', { hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false });
    }
  }, [me.timezone]);
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(id);
  }, []);
  return <span className="clk">{fmt.format(new Date(now + offset))}</span>;
}

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  useEffect(() => {
    connect();
    const load = () => api<Me>('GET', '/api/me').then(setMe).catch(report);
    void load();
    const id = setInterval(load, 60_000);
    return () => clearInterval(id);
  }, []);
  useEffect(() => {
    if (me?.user.theme) setTheme(me.user.theme as ThemePref);
  }, [me?.user.theme]);
  if (!me) return null;
  return <Main me={me} />;
}

function Main({ me }: { me: Me }) {
  useLang();
  const { pages, sounds, rooms, connected } = useLive();
  const [tab, setTabState] = useState<'carts' | 'lib'>(kept('tab') === 'lib' ? 'lib' : 'carts');
  const [roomName, setRoomName] = useState<string | null>(kept('room'));
  const [pageId, setPageId] = useState<string | null>(kept('page'));
  const [edit, setEdit] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [dests, setDests] = useState<Dest[]>([]);
  useEffect(() => {
    const load = () =>
      api<{ destinations: Dest[] }>('GET', '/api/destinations')
        .then((v) => setDests(v.destinations))
        .catch(() => {});
    void load();
    const id = setInterval(load, 10_000);
    return () => clearInterval(id);
  }, []);
  const setTab = (t: 'carts' | 'lib') => {
    setTabState(t);
    keep('tab', t);
  };
  const pickPage = (id: string) => {
    setPageId(id);
    keep('page', id);
  };
  const pickRoom = (r: string) => {
    setRoomName(r);
    keep('room', r);
  };
  const page = pages.find((p) => p.id === pageId) ?? pages[0];
  // La régie : celle choisie, sinon la première du poste, sinon la première.
  const roomInfo = me.rooms.find((r) => r.name === roomName) ?? me.rooms.find((r) => r.mine) ?? me.rooms[0];
  const room = rooms.find((r) => r.room === roomInfo?.name);
  const air = !!roomInfo?.air && !!room;
  const byId = useMemo(() => new Map(sounds.map((s) => [s.id, s])), [sounds]);
  const canEdit = me.rights.edit;
  const decks = room?.decks ?? [];

  const play = (slot: number) => {
    if (!page || !room) return;
    if (!air) {
      toast(me.rights.play ? 'Ce poste n’est pas dans cette régie' : 'Pas permis', 'error');
      return;
    }
    void call('POST', `/api/rooms/${encodeURIComponent(room.room)}/play`, { page: page.id, slot });
  };

  // Le clavier : la touche d'une cartouche de la page la lance.
  const live = useRef({ page, play });
  live.current = { page, play };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
      const tg = e.target as HTMLElement | null;
      if (tg?.closest('input, textarea, select, [contenteditable="true"]') || document.querySelector('.st-modal, .st-ctx-menu')) return;
      const k = keyName(e);
      const { page: p, play: go } = live.current;
      const c = k && p?.carts.find((x) => x.key === k);
      if (!c) return;
      e.preventDefault();
      go(c.slot);
    };
    addEventListener('keydown', key);
    return () => removeEventListener('keydown', key);
  }, []);

  const roomMenu = (e: MouseEvent) => {
    if (me.rooms.length < 2) return;
    openContextMenu(
      e,
      me.rooms.map((r) => ({ label: r.name, onClick: () => pickRoom(r.name) })),
    );
  };
  // Des fichiers glissés sur la page : un voile, puis la bibliothèque (une cartouche les prend elle-même).
  const [drag, setDrag] = useState(false);
  useEffect(() => {
    if (!canEdit) return;
    let depth = 0;
    const files = (e: DragEvent) => !!e.dataTransfer?.types.includes('Files');
    const enter = (e: DragEvent) => files(e) && ++depth && setDrag(true);
    const leave = (e: DragEvent) => files(e) && --depth <= 0 && ((depth = 0), setDrag(false));
    const over = (e: DragEvent) => files(e) && e.preventDefault();
    const drop = (e: DragEvent) => {
      depth = 0;
      setDrag(false);
      if (!files(e)) return;
      e.preventDefault();
      void sendFiles(soundFiles(e.dataTransfer?.files));
    };
    addEventListener('dragenter', enter);
    addEventListener('dragleave', leave);
    addEventListener('dragover', over);
    addEventListener('drop', drop);
    return () => {
      removeEventListener('dragenter', enter);
      removeEventListener('dragleave', leave);
      removeEventListener('dragover', over);
      removeEventListener('drop', drop);
    };
  }, [canEdit]);
  const playing = page ? new Set(decks.filter((d) => d.page === page.id).map((d) => d.cart)).size : 0;

  return (
    <div className="sd">
      <TopBar
        module="Sound"
        end={
          <>
            <button type="button" className="room" disabled={me.rooms.length < 2} onClick={roomMenu}>
              <Monitor />
              {roomInfo?.name}
              {me.rooms.length > 1 && <Chevron />}
            </button>
            <Clock me={me} />
            <StatusPill connected={connected} />
            <UserMenu name={me.user.display || me.user.name} role={me.user.admin ? 'Administrateur des serveurs' : undefined} named onSignOut={() => (location.href = me.cockpit ? `${me.cockpit}?logout=1` : '/')} />
          </>
        }
      >
        <div className="st-tabs">
          <button type="button" className={tab === 'carts' ? 'on' : ''} onClick={() => setTab('carts')}>
            <GridIcon />
            Cartouchier
          </button>
          <button type="button" className={tab === 'lib' ? 'on' : ''} onClick={() => setTab('lib')}>
            <Music />
            Bibliothèque
          </button>
        </div>
      </TopBar>
      <div className="body">
        {tab === 'lib' ? <LibraryNav sounds={sounds} canEdit={canEdit} /> : <PagesNav pages={pages} current={page?.id} decks={decks} canEdit={canEdit} onPick={pickPage} />}
        <main className="center">
          {page && (
            <>
              <div className="ph">
                <div>
                  <h1>{page.name}</h1>
                  <p>
                    {page.carts.length} cartouche{page.carts.length > 1 ? 's' : ''}
                    {playing > 0 && ` · ${playing} en lecture`}
                  </p>
                </div>
                <div className="sp" />
                {canEdit && (
                  <>
                    <div className="segmented">
                      {LAYOUTS.map(([v, label]) => (
                        <button key={v} type="button" className={page.layout === v ? 'on' : ''} onClick={() => void call('PUT', `/api/pages/${page.id}`, { layout: v })}>
                          {label}
                        </button>
                      ))}
                    </div>
                    <button type="button" className={`btn ghost${edit ? ' on' : ''}`} onClick={() => setEdit(!edit)}>
                      <Pencil />
                      Modifier
                    </button>
                  </>
                )}
              </div>
              <Grid page={page} sounds={byId} decks={decks} cued={room?.cued ?? []} edit={edit && canEdit} canEdit={canEdit} onPlay={play} onOpen={(slot) => canEdit && setOpen(slot)} />
            </>
          )}
        </main>
        <Side room={room} air={air} sounds={byId} dests={dests} />
      </div>
      {drag && <div className="drop-veil">Déposer pour importer</div>}
      {open !== null && page && <CartDialog key={`${page.id}/${open}`} page={page} slot={open} sounds={sounds} onClose={() => setOpen(null)} />}
    </div>
  );
}
