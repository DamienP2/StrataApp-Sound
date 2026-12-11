// Les icônes de la maquette (traits de 1,9, comme celles de LiveCut).
import type { ReactNode } from 'react';

function I({ children, size = 15 }: { children: ReactNode; size?: number }) {
  return (
    <svg className="i" viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth={1.9} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {children}
    </svg>
  );
}

export const Grid = () => (
  <I>
    <rect x="3" y="3" width="7" height="7" rx="1.5" />
    <rect x="14" y="3" width="7" height="7" rx="1.5" />
    <rect x="3" y="14" width="7" height="7" rx="1.5" />
    <rect x="14" y="14" width="7" height="7" rx="1.5" />
  </I>
);
export const Music = () => (
  <I>
    <path d="M9 18V5l12-2v13" />
    <circle cx="6" cy="18" r="3" />
    <circle cx="18" cy="16" r="3" />
  </I>
);
export const Monitor = () => (
  <I>
    <rect x="2" y="4" width="20" height="14" rx="2" />
    <path d="M8 22h8" />
  </I>
);
export const Chevron = () => (
  <I>
    <path d="m6 9 6 6 6-6" />
  </I>
);
export const Pencil = () => (
  <I>
    <path d="M12 20h9" />
    <path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4Z" />
  </I>
);
export const Loop = () => (
  <I>
    <path d="M17 2l4 4-4 4" />
    <path d="M3 11V9a3 3 0 0 1 3-3h15" />
    <path d="M7 22l-4-4 4-4" />
    <path d="M21 13v2a3 3 0 0 1-3 3H3" />
  </I>
);
export const Fade = () => (
  <I>
    <path d="M3 20 21 4" />
  </I>
);
export const Next = () => (
  <I>
    <path d="M5 12h14" />
    <path d="m13 6 6 6-6 6" />
  </I>
);
export const Stop = () => (
  <I>
    <rect x="6" y="6" width="12" height="12" rx="1.5" />
  </I>
);
export const Play = () => (
  <I size={13}>
    <path d="M7 4.5v15l12-7.5z" />
  </I>
);
export const Headphones = () => (
  <I size={12}>
    <path d="M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3" />
  </I>
);
export const Lock = () => (
  <I>
    <rect x="4" y="11" width="16" height="10" rx="2" />
    <path d="M8 11V7a4 4 0 0 1 8 0v4" />
  </I>
);
export const Pause = () => (
  <I size={13}>
    <path d="M8 5v14" />
    <path d="M16 5v14" />
  </I>
);
export const Log = () => (
  <I>
    <path d="M8 6h13" />
    <path d="M8 12h13" />
    <path d="M8 18h13" />
    <path d="M3 6h.01" />
    <path d="M3 12h.01" />
    <path d="M3 18h.01" />
  </I>
);
