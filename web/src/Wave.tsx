// La forme d'onde d'un son (ses crêtes, ramenées à la plus forte), sur la partie [from, to] (0 à 1) : en gris, puis jouée
// jusqu'à `progress` dans la couleur donnée, avec la tête de lecture.
import { memo, useId } from 'react';

interface Props {
  peaks: number[];
  bars: number;
  /** Le plus fort du son entier, quand on n'en montre qu'une partie. */
  top?: number;
  from?: number;
  to?: number;
  progress?: number;
  color?: string;
  w?: number;
  h?: number;
  head?: boolean;
}

function bars(peaks: number[], n: number, from: number, to: number, w: number, h: number, most?: number) {
  let d = '';
  const len = peaks.length;
  // Ramenée au plus fort du son : la forme se lit même pour un son faible.
  let top = most ?? 1;
  if (!most) for (const v of peaks) top = Math.max(top, v);
  for (let k = 0; k < n; k++) {
    let p = 0;
    if (len) {
      const a = Math.floor((from + ((to - from) * k) / n) * len);
      const b = Math.max(a + 1, Math.floor((from + ((to - from) * (k + 1)) / n) * len));
      for (let i = a; i < Math.min(b, len); i++) p = Math.max(p, peaks[i]);
    }
    const a = Math.max(1 / h, (p / top) * 0.92 + 0.04);
    const x = (k * w) / n;
    const bw = (w / n) * 0.6;
    const y = ((1 - a) * h) / 2;
    d += `M${x.toFixed(1)} ${y.toFixed(1)}h${bw.toFixed(1)}v${Math.max(1, a * h).toFixed(1)}h-${bw.toFixed(1)}z`;
  }
  return d;
}

export const Wave = memo(function Wave({ peaks, bars: n, top, from = 0, to = 1, progress = 0, color = '#fff', w = 300, h = 36, head = true }: Props) {
  const id = useId();
  const d = bars(peaks, n, from, to, w, h, top);
  const p = Math.min(1, Math.max(0, progress));
  return (
    <svg viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none">
      <defs>
        <clipPath id={id}>
          <rect width={p * w} height={h} />
        </clipPath>
      </defs>
      <path d={d} fill="var(--wave-off)" />
      {p > 0 && <path d={d} fill={color} clipPath={`url(#${id})`} />}
      {head && p > 0 && p < 1 && <rect x={p * w} width={1.5} height={h} fill="#fff" />}
    </svg>
  );
});
