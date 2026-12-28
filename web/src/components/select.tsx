import { type KeyboardEvent, useEffect, useId, useRef, useState } from 'react';
import { Icon } from './icon';

export interface Choice {
  value: string;
  label: string;
}

interface Props {
  /** The id of the visible text that names this control. */
  labelledBy: string;
  value: string;
  choices: Choice[];
  onChange: (value: string) => void;
  className?: string;
}

const ROW = 44;

/** A dropdown drawn by the site, so it looks the same everywhere. It follows the select-only combobox pattern. */
export function Select({ labelledBy, value, choices, onChange, className = '' }: Props) {
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const chosen = Math.max(
    0,
    choices.findIndex(c => c.value === value),
  );
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(chosen);
  const [above, setAbove] = useState(false);

  const show = (at = chosen) => {
    const room = box.current?.getBoundingClientRect();
    const tall = Math.min(choices.length * ROW + 8, 18 * 16);
    setAbove(!!room && room.bottom + tall > window.innerHeight && room.top > tall);
    setActive(at);
    setOpen(true);
  };
  const choose = (at: number) => {
    setOpen(false);
    const choice = choices[at];
    if (choice && choice.value !== value) onChange(choice.value);
  };

  useEffect(() => {
    if (!open) return;
    list.current?.children[active]?.scrollIntoView({ block: 'nearest' });
  }, [open, active]);

  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener('pointerdown', away);
    return () => document.removeEventListener('pointerdown', away);
  }, [open]);

  const key = (e: KeyboardEvent) => {
    const last = choices.length - 1;
    const move = (at: number) => {
      e.preventDefault();
      if (open) setActive(Math.min(last, Math.max(0, at)));
      else show(Math.min(last, Math.max(0, at)));
    };
    switch (e.key) {
      case 'ArrowDown':
        return open ? move(active + 1) : move(chosen);
      case 'ArrowUp':
        return open ? move(active - 1) : move(chosen);
      case 'Home':
        return move(0);
      case 'End':
        return move(last);
      case 'PageDown':
        return open && move(active + 5);
      case 'PageUp':
        return open && move(active - 5);
      case 'Enter':
      case ' ':
        e.preventDefault();
        return open ? choose(active) : show();
      case 'Escape':
        if (open) {
          e.preventDefault();
          setOpen(false);
        }
        return;
      case 'Tab':
        return open && choose(active);
    }
    if (e.key.length === 1 && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const letter = e.key.toLowerCase();
      const start = open ? active : chosen;
      const order = choices.map((_, i) => (start + 1 + i) % choices.length);
      const found = order.find(i => choices[i]!.label.toLowerCase().startsWith(letter));
      if (found !== undefined) move(found);
    }
  };

  return (
    <div ref={box} className={`relative ${className}`}>
      <button
        type="button"
        role="combobox"
        aria-labelledby={labelledBy}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={`${id}-list`}
        aria-activedescendant={open ? `${id}-${active}` : undefined}
        className="field flex items-center justify-between gap-3 pr-3 text-left text-sm font-normal hover:bg-shade"
        onClick={e => {
          // Safari does not focus a button when it is clicked, and the keyboard needs focus here.
          e.currentTarget.focus();
          if (open) setOpen(false);
          else show();
        }}
        onKeyDown={key}
        onBlur={() => setOpen(false)}>
        <span className="truncate">{choices[chosen]?.label}</span>
        <Icon name="chevron" className={`size-4 text-faint transition-transform duration-150 ${open ? '-rotate-90' : 'rotate-90'}`} />
      </button>
      <div
        ref={list}
        id={`${id}-list`}
        role="listbox"
        aria-labelledby={labelledBy}
        tabIndex={-1}
        hidden={!open}
        onPointerDown={e => e.preventDefault()}
        className={`absolute z-20 max-h-72 min-w-full overflow-y-auto rounded-md border border-line bg-paper p-1 shadow-[0_8px_24px_rgb(0_0_0/0.14)] dark:shadow-[0_8px_24px_rgb(0_0_0/0.5)] ${above ? 'bottom-full mb-1' : 'top-full mt-1'}`}>
        {choices.map((choice, i) => (
          // biome-ignore lint/a11y/useKeyWithClickEvents: the combobox handles the keyboard, as the pattern asks
          <div
            key={choice.value}
            id={`${id}-${i}`}
            role="option"
            tabIndex={-1}
            aria-selected={i === chosen}
            className={`flex min-h-11 cursor-pointer items-center justify-between gap-4 rounded-sm px-3 text-sm whitespace-nowrap ${i === active ? 'bg-shade-strong' : ''} ${i === chosen ? 'font-semibold' : ''}`}
            onPointerMove={() => setActive(i)}
            onClick={() => choose(i)}>
            {choice.label}
            {i === chosen && <Icon name="check" className="size-4" />}
          </div>
        ))}
      </div>
    </div>
  );
}
