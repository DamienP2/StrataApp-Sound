// La coquille de Sound : le rail à gauche (Cartouches, Bibliothèque, Journal), la barre du haut (la
// régie, le poste qui la commande, l'écoute au casque, l'heure, la liaison, l'utilisateur), la page choisie, la lecture et la
// sortie de la régie à droite. La régie est celle du poste de travail (déclaré dans le Core) ; hors
// poste, on prépare : rien ne part à l'antenne. Chaque touche lance sa cartouche de la page montrée.
import { useEffect, useMemo, useRef, useState } from 'react';
import { StatusPill, TopBar, UserMenu, setTheme, toast, useLang, type ThemePref } from '@strata/ui';
import { api, call, report } from './api';
import { CartDialog } from './CartDialog';
import { Grid } from './Grid';
import { Grid as GridIcon, Headphones, Lock, Log, Music, Pencil } from './icons';
import { Journal } from './Journal';
import { connect, useLive } from './live';
import { GroupsDialog } from './Groups';
import { LibraryNav, PagesNav } from './Nav';
import { setPhonesVolume, stopPhones, usePhones } from './phones';
import { sendFiles, soundFiles } from './uploads';
import { Library } from './Library';
import { ArrowUpRight, Hand, Layers, Redo2, Settings, Undo2 } from 'lucide-react';
import { Side } from './Side';
import { keyName } from './util';
import type { LibRights, Me, Page, Right } from './types';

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

/** L'écoute au casque : la cartouche écoutée, le volume, CLEAR SOLO. */
function SoloBar() {
  const { name, vol, cart } = usePhones();
  return (
    <div className="solo">
      <Headphones />
      <b>{cart ? name : '–'}</b>
      <input type="range" min={0} max={1} step={0.01} value={vol} aria-label="Casque" title={`${Math.round(vol * 100)} %`} onChange={(e) => setPhonesVolume(Number(e.target.value))} />
      <button type="button" disabled={!cart} onClick={stopPhones}>
        CLEAR SOLO
      </button>
    </div>
  );
}

export function App() {
  const [me, setMe] = useState<Me | null>(null);
  useEffect(() => {
    connect();
    const load = () => api<Me>('GET', '/api/me').then(setMe).catch(report);
    void load();
    const id = setInterval(load, 30_000);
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
  const { pages: all, sounds, groups, steps, rooms, hands, connected } = useLive();
  const kept0 = kept('tab');
  const can = (r: Right) => me.rights.includes(r);
  const [tab0, setTabState] = useState<'carts' | 'lib' | 'log'>(kept0 === 'lib' || kept0 === 'log' ? kept0 : 'carts');
  const tab = tab0 === 'log' && !can('sound.journal') ? 'carts' : tab0;
  const [pageId, setPageId] = useState<string | null>(kept('page'));
  const [edit, setEdit] = useState(false);
  const [open, setOpen] = useState<number | null>(null);
  const [groupsOpen, setGroupsOpen] = useState(false);
  const setTab = (t: 'carts' | 'lib' | 'log') => {
    setTabState(t);
    keep('tab', t);
  };
  const pickPage = (id: string) => {
    setPageId(id);
    keep('page', id);
  };
  // La régie : celle du poste s'il y a l'antenne, sinon une où il l'a, sinon une qu'il prépare ; la
  // page d'une autre de ses régies montre celle-ci.
  const seenRooms = me.rooms.filter((r) => r.mine || r.prep);
  const first = (l: Me['rooms']) => l.find((r) => r.name === me.user.station?.room) ?? l[0];
  const home = first(me.rooms.filter((r) => r.mine)) ?? first(seenRooms);
  const names = me.rooms.map((r) => r.name);
  // Les pages de ses régies et celles de toutes.
  const shown = (p: Page) => !names.includes(p.room ?? '') || seenRooms.some((r) => r.name === p.room);
  const pages = all.filter(shown);
  const page = pages.find((p) => p.id === pageId) ?? pages.find((p) => p.room && p.room === home?.name) ?? pages[0];
  const roomInfo = seenRooms.find((r) => r.name === page?.room) ?? home;
  const prep = !roomInfo?.mine;
  const room = rooms.find((r) => r.room === roomInfo?.name);
  // La main : à un autre poste, il faut la prendre.
  const hand = roomInfo && hands[roomInfo.name];
  const held = !!hand && hand.id !== me.hand;
  const mayAir = !prep && !!room && (can('sound.play') || can('sound.stopall') || can('sound.level'));
  const onAir = mayAir && !held;
  const air = onAir && can('sound.play');
  const byId = useMemo(() => new Map(sounds.map((s) => [s.id, s])), [sounds]);
  const lib: LibRights = { import: me.prep && can('sound.lib.import'), rename: me.prep && can('sound.lib.rename'), delete: me.prep && can('sound.lib.delete') };
  /** Préparer une page : celle d'une régie qu'il prépare, ou de toutes. */
  const edits = (r: Right, p?: Page) => can(r) && !!p && (me.rooms.find((x) => x.name === p.room) ?? me).prep;
  const canCarts = edits('sound.carts', page);
  const canPages = edits('sound.pages', page);
  const canGroups = me.prep && can('sound.groups');
  const canPage = canCarts || canPages || (canGroups && edits('sound.groups', page));
  /** Annuler, rétablir : ce qu'il a changé lui-même. */
  const canUndo = me.prep && (can('sound.carts') || can('sound.pages') || can('sound.pages.delete'));
  /** Son poste a l'antenne de cette page. */
  const at = page && names.includes(page.room ?? '') ? !!roomInfo?.mine : me.rooms.some((r) => r.mine);
  const canEnd = canCarts || (at && can('sound.play'));
  const canLock = edits('sound.lock', page) || (at && can('sound.lock'));
  const decks = room?.decks ?? [];

  // La page choisie de dehors (API, OSC) pour cette régie.
  const seen = useRef<number | null>(null);
  const sel = rooms.find((r) => r.room === home?.name)?.page;
  useEffect(() => {
    if (!sel) return;
    if (seen.current !== null && seen.current !== sel[1]) {
      pickPage(sel[0]);
      setTab('carts');
    }
    seen.current = sel[1];
  }, [sel?.[1]]);

  const play = (slot: number) => {
    if (!page || !room) return;
    if (!air) {
      toast(prep ? 'Préparation : rien ne part à l’antenne' : held && mayAir ? `Main : ${hand.name}` : 'Pas permis', 'error');
      return;
    }
    void call('POST', `/api/rooms/${encodeURIComponent(room.room)}/play`, { page: page.id, slot });
  };
  const openCart = (slot: number) => {
    if (!page || !canCarts) return;
    if (page.locked) toast('Page verrouillée', 'error');
    else setOpen(slot);
  };

  const step = async (what: 'undo' | 'redo') => {
    const r = (await call('POST', `/api/ui/${what}`)) as { page: string } | undefined;
    if (r?.page) pickPage(r.page);
  };
  const editing = !!page && canUndo && canPage && edit && !page.locked && tab === 'carts';

  // Le clavier : la touche d'une cartouche de la page la lance.
  const live = useRef({ page, play, step, editing, steps });
  live.current = { page, play, step, editing, steps };
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      const tg = e.target as HTMLElement | null;
      if (tg?.closest('input, textarea, select, [contenteditable="true"]') || document.querySelector('.st-modal, .st-ctx-menu')) return;
      if ((e.ctrlKey || e.metaKey) && !e.altKey && live.current.editing) {
        const z = e.key.toLowerCase();
        const back = z === 'z' && !e.shiftKey;
        if (!back && z !== 'z' && z !== 'y') return;
        e.preventDefault();
        if (live.current.steps[back ? 0 : 1]) void live.current.step(back ? 'undo' : 'redo');
        return;
      }
      if (e.ctrlKey || e.metaKey || e.altKey || e.repeat) return;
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

  // Des fichiers glissés sur la page : un voile, puis la bibliothèque (une cartouche les prend elle-même).
  const [drag, setDrag] = useState(false);
  useEffect(() => {
    if (!lib.import) return;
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
  }, [lib.import]);
  const locked = !!page?.locked;

  return (
    <div className="sd">
      <TopBar
        module="Sound"
        end={
          <>
            <SoloBar />
            <Clock me={me} />
            <StatusPill connected={connected} />
            <UserMenu name={me.user.display || me.user.name} role={me.user.admin ? 'Administrateur des serveurs' : undefined} named onSignOut={() => (location.href = me.cockpit ? `${me.cockpit}?logout=1` : '/')} />
          </>
        }
      >
        <div className="who">
          {prep ? <span className="tag">PRÉPARATION</span> : null}
          <b>{roomInfo?.name}</b>
          {hand && (
            <span className="tag hand" title="Main">
              <Hand size={11} />
              {hand.name}
            </span>
          )}
          {held && mayAir && (
            <button type="button" className="btn" onClick={() => void call('POST', `/api/rooms/${encodeURIComponent(roomInfo!.name)}/hand`)}>
              Prendre la main
            </button>
          )}
        </div>
      </TopBar>
      <div className="shell">
        <nav className="rail">
          {(
            [
              ['carts', 'Cartouches', <GridIcon key="i" />],
              ['lib', 'Bibliothèque', <Music key="i" />],
              ['log', 'Journal', <Log key="i" />],
            ] as const
          ).filter(([v]) => v !== 'log' || can('sound.journal')).map(([v, label, icon]) => (
            <button key={v} type="button" className={tab === v ? 'on' : ''} title={label} aria-label={label} onClick={() => setTab(v)}>
              {icon}
            </button>
          ))}
          <span className="sp" />
          {me.user.admin && me.cockpit && (
            <>
              <span className="sep" />
              <button type="button" title="Réglages (dans Strata Core)" aria-label="Réglages (dans Strata Core)" onClick={() => (location.href = new URL('reglages/applis/sound', new URL(me.cockpit!, location.href)).toString())}>
                <Settings size={18} />
                <ArrowUpRight size={10} className="outw" />
              </button>
            </>
          )}
        </nav>
        {tab === 'log' ? (
          <Journal me={me} />
        ) : tab === 'lib' ? (
          <Library sounds={sounds} pages={all} can={lib} />
        ) : (
          <main className="center">
            <div className="bar">
              <PagesNav pages={pages} rooms={names} sounds={byId} current={page?.id} decks={decks} canNew={me.prep && can('sound.pages')} canImport={lib.import} edits={edits} giveTo={me.rooms.filter((r) => r.prep).map((r) => r.name)} onPick={pickPage} />
              <span className="sp" />
              {page && canPage && edit && !locked && (
                <>
                  {canUndo && (
                    <>
                      <button type="button" className="btn ghost sq" title="Annuler" aria-label="Annuler" disabled={!steps[0]} onClick={() => void step('undo')}>
                        <Undo2 size={15} />
                      </button>
                      <button type="button" className="btn ghost sq" title="Rétablir" aria-label="Rétablir" disabled={!steps[1]} onClick={() => void step('redo')}>
                        <Redo2 size={15} />
                      </button>
                    </>
                  )}
                  {canGroups && (
                    <button type="button" className="btn ghost" onClick={() => setGroupsOpen(true)}>
                      <Layers size={14} />
                      Groupes
                    </button>
                  )}
                </>
              )}
              {page && canPages && edit && !locked && (
                <div className="segmented">
                  {LAYOUTS.map(([v, label]) => (
                    <button key={v} type="button" className={page.layout === v ? 'on' : ''} onClick={() => void call('PUT', `/api/ui/pages/${page.id}`, { layout: v })}>
                      {label}
                    </button>
                  ))}
                </div>
              )}
              {page && canLock && (
                <button
                  type="button"
                  className={`btn ghost sq${locked ? ' on' : ''}`}
                  title="Verrou antenne"
                  aria-label="Verrou antenne"
                  onClick={() => {
                    setEdit(false);
                    void call('PUT', `/api/ui/pages/${page.id}/lock`, { locked: !locked });
                  }}
                >
                  <Lock />
                </button>
              )}
              {page && canPage && !locked && (
                <button type="button" className={`btn ghost${edit ? ' on' : ''}`} onClick={() => setEdit(!edit)}>
                  <Pencil />
                  Modifier
                </button>
              )}
            </div>
            <div className="work">
              {edit && canCarts && !locked && <LibraryNav sounds={sounds} pages={all} can={lib} />}
              {page && <Grid page={page} groups={groups} sounds={byId} decks={decks} cued={room?.cued ?? []} edit={edit && canPage && !locked} canEdit={canCarts} canImport={lib.import} canEnd={canEnd} air={air} onPlay={play} onOpen={openCart} />}
            </div>
          </main>
        )}
        <Side room={room} air={air} all={onAir && can('sound.stopall')} level={onAir && can('sound.level')} sounds={byId} />
      </div>
      {drag && tab !== 'carts' && <div className="drop-veil">Déposer pour importer</div>}
      {groupsOpen && <GroupsDialog groups={groups} onClose={() => setGroupsOpen(false)} />}
      {open !== null && page && <CartDialog key={`${page.id}/${open}`} page={page} pages={all.filter((p) => shown(p) || p.carts.some((c) => c.id === page.carts.find((x) => x.slot === open)?.then))} slot={open} sounds={sounds} groups={groups} canImport={lib.import} onClose={() => setOpen(null)} />}
    </div>
  );
}
