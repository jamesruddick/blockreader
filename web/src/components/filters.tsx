import { type FormEvent, type ReactNode, useEffect, useId, useState } from 'react';
import type { Level } from '@/api/types';
import { KINDS, kindName, LEVELS, levelHint, levelName } from '@/lib/format';
import { Button } from './button';
import { Icon } from './icon';
import { Select } from './select';

interface Props {
  params: URLSearchParams;
  /** Changes some filters. An empty value clears one. */
  onChange: (changes: Record<string, string>) => void;
}

function Label({ name, children, className = '' }: { name: string; children: ReactNode; className?: string }) {
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: the control is passed in as a child
    <label className={`block min-w-0 text-sm font-medium ${className}`}>
      <span className="mb-1 block">{name}</span>
      {children}
    </label>
  );
}

export const levelsOf = (params: URLSearchParams) => (params.get('level') ?? 'clear').split(',') as Level[];

const KIND_CHOICES = [{ value: '', label: 'All Types' }, ...KINDS.map(kind => ({ value: kind, label: kindName[kind] }))];

/** Filters that fold away on smaller screens. Level and text stay in view everywhere. */
const FOLDED = ['kind', 'from', 'to'];

export function Filters({ params, onChange }: Props) {
  const levels = levelsOf(params);
  const [open, setOpen] = useState(false);
  const more = useId();
  const kind = useId();
  const saved = { q: params.get('q') ?? '', from: params.get('from') ?? '', to: params.get('to') ?? '' };
  const [typed, setTyped] = useState(saved);
  // biome-ignore lint/correctness/useExhaustiveDependencies: follows the address, which other controls change too
  useEffect(() => setTyped(saved), [saved.q, saved.from, saved.to]);

  const type = (name: keyof typeof typed) => (e: { target: { value: string } }) => setTyped(t => ({ ...t, [name]: e.target.value }));
  const submit = (e: FormEvent) => {
    e.preventDefault();
    onChange(typed);
  };
  const toggle = (level: Level) => {
    const next = LEVELS.filter(l => (l === level ? !levels.includes(l) : levels.includes(l)));
    if (next.length > 0) onChange({ level: next.join(',') === 'clear' ? '' : next.join(',') });
  };
  const active = ['q', 'level', 'kind', 'from', 'to', 'order'].some(name => params.get(name));
  const folded = FOLDED.filter(name => params.get(name)).length;

  return (
    <div className="mb-6 grid gap-4">
      <fieldset>
        <legend className="mb-1 text-sm font-medium">Level</legend>
        <div className="flex flex-wrap gap-1.5">
          {LEVELS.map(level => (
            <Button key={level} aria-pressed={levels.includes(level)} title={levelHint[level]} look="chip" onClick={() => toggle(level)}>
              {levels.includes(level) && <Icon name="check" className="size-3.5" />}
              {levelName[level]}
            </Button>
          ))}
        </div>
      </fieldset>
      <form onSubmit={submit} className="grid gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(9rem,1.2fr)_minmax(0,1fr)_minmax(0,1fr)_auto] lg:items-end lg:gap-3">
        <div className="flex items-end gap-2">
          <Label name="Text" className="flex-1">
            <input
              className="field font-normal"
              type="search"
              enterKeyHint="search"
              maxLength={200}
              placeholder="Words to Find"
              value={typed.q}
              onChange={type('q')}
            />
          </Label>
          <Button className="lg:hidden" aria-expanded={open} aria-controls={more} onClick={() => setOpen(o => !o)}>
            <Icon name="settings" className="size-4" />
            {open ? 'Hide Filters' : 'Filters'}
            {folded > 0 && !open && ` (${folded} On)`}
          </Button>
        </div>
        <div id={more} className={`${open ? 'grid' : 'hidden'} grid-cols-2 gap-4 sm:grid-cols-3 lg:contents`}>
          <div className="min-w-0 max-sm:col-span-full">
            <span id={kind} className="mb-1 block text-sm font-medium">
              Type
            </span>
            <Select labelledBy={kind} value={params.get('kind') ?? ''} choices={KIND_CHOICES} onChange={value => onChange({ kind: value })} />
          </div>
          <Label name="From Block">
            <input className="field font-normal" type="number" min={0} max={4294967295} placeholder="First" value={typed.from} onChange={type('from')} />
          </Label>
          <Label name="To Block">
            <input className="field font-normal" type="number" min={0} max={4294967295} placeholder="Last" value={typed.to} onChange={type('to')} />
          </Label>
          <div className="col-span-full flex items-end gap-2 lg:col-auto">
            <Button type="submit" look="primary" className="max-lg:flex-1">
              Apply
            </Button>
            {active && (
              <Button className="max-lg:flex-1" onClick={() => onChange({ q: '', level: '', kind: '', from: '', to: '', order: '' })}>
                Clear
              </Button>
            )}
          </div>
        </div>
      </form>
    </div>
  );
}
