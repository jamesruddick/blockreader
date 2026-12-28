import { type FormEvent, type ReactNode, useEffect, useState } from 'react';
import type { Level } from '@/api/types';
import { KINDS, kindName, LEVELS, levelHint, levelName } from '@/lib/format';
import { Button } from './button';

interface Props {
  params: URLSearchParams;
  /** Changes some filters. An empty value clears one. */
  onChange: (changes: Record<string, string>) => void;
}

function Label({ name, children, className = '' }: { name: string; children: ReactNode; className?: string }) {
  return (
    // biome-ignore lint/a11y/noLabelWithoutControl: the control is passed in as a child
    <label className={`block text-sm font-medium ${className}`}>
      <span className="mb-1 block">{name}</span>
      {children}
    </label>
  );
}

export const levelsOf = (params: URLSearchParams) => (params.get('level') ?? 'clear').split(',') as Level[];

export function Filters({ params, onChange }: Props) {
  const levels = levelsOf(params);
  const [open, setOpen] = useState(false);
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
  const active = ['q', 'level', 'kind', 'from', 'to', 'order'].filter(name => params.get(name)).length;

  return (
    <div className="mb-4">
      <Button className="w-full lg:hidden" aria-expanded={open} onClick={() => setOpen(o => !o)}>
        {open ? 'Hide Filters' : 'Filters'}
        {active > 0 && !open && ` (${active} On)`}
      </Button>
      <form
        onSubmit={submit}
        className={`${open ? 'max-lg:mt-4' : 'max-lg:hidden'} grid gap-4 sm:grid-cols-2 lg:grid-cols-[minmax(0,2fr)_repeat(4,minmax(0,1fr))_auto]`}>
        <fieldset className="sm:col-span-full">
          <legend className="mb-1 text-sm font-medium">Level</legend>
          <div className="flex flex-wrap gap-2">
            {LEVELS.map(level => (
              <Button key={level} aria-pressed={levels.includes(level)} title={levelHint[level]} onClick={() => toggle(level)}>
                {levelName[level]}
              </Button>
            ))}
          </div>
        </fieldset>
        <Label name="Text" className="max-lg:sm:col-span-full">
          <input className="field font-normal" type="search" maxLength={200} placeholder="Words to Find" value={typed.q} onChange={type('q')} />
        </Label>
        <Label name="Type">
          <select className="field font-normal" value={params.get('kind') ?? ''} onChange={e => onChange({ kind: e.target.value })}>
            <option value="">All Types</option>
            {KINDS.map(kind => (
              <option key={kind} value={kind}>
                {kindName[kind]}
              </option>
            ))}
          </select>
        </Label>
        <Label name="Order">
          <select className="field font-normal" value={params.get('order') ?? ''} onChange={e => onChange({ order: e.target.value })}>
            <option value="">Oldest First</option>
            <option value="newest">Newest First</option>
          </select>
        </Label>
        <Label name="From Block">
          <input className="field font-normal" type="number" min={0} max={4294967295} placeholder="First" value={typed.from} onChange={type('from')} />
        </Label>
        <Label name="To Block">
          <input className="field font-normal" type="number" min={0} max={4294967295} placeholder="Last" value={typed.to} onChange={type('to')} />
        </Label>
        <div className="flex items-end gap-2 max-lg:sm:col-span-full">
          <Button type="submit" look="primary" className="max-lg:flex-1">
            Apply
          </Button>
          {active > 0 && (
            <Button className="max-lg:flex-1" onClick={() => onChange({ q: '', level: '', kind: '', from: '', to: '', order: '' })}>
              Clear
            </Button>
          )}
        </div>
      </form>
    </div>
  );
}
