import type { Density } from '@/api/types';

export interface Bin {
  from: number;
  to: number;
  count: number;
}

/** Groups sections of the chain so that at most `max` bars are drawn. */
export function binsOf(density: Density, last: number, max: number): Bin[] {
  const sections = Math.floor(last / density.size) + 1;
  const group = Math.ceil(sections / max);
  return Array.from({ length: Math.ceil(sections / group) }, (_, n) => {
    let count = 0;
    for (let i = n * group; i < (n + 1) * group; i++) count += density.sections[i] ?? 0;
    return { from: n * group * density.size, to: Math.min((n + 1) * group * density.size - 1, last), count };
  });
}
