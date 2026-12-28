import { type ReactNode, useId, useState } from 'react';
import { Icon } from './icon';

/** A row that opens to show more. What is inside only loads once opened. */
export function Disclosure({ title, children, startOpen = false }: { title: ReactNode; children: () => ReactNode; startOpen?: boolean }) {
  const [open, setOpen] = useState(startOpen);
  const id = useId();
  return (
    <div className="border-b border-line">
      <button
        type="button"
        aria-expanded={open}
        aria-controls={id}
        onClick={() => setOpen(o => !o)}
        className="flex min-h-12 w-full items-center gap-3 py-2 text-left hover:bg-shade">
        <Icon name="chevron" className={`size-4 transition-transform duration-150 ${open ? 'rotate-90' : ''}`} />
        <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-4 gap-y-1">{title}</span>
      </button>
      <div id={id} hidden={!open} className="pb-5 sm:pl-7">
        {open && children()}
      </div>
    </div>
  );
}
