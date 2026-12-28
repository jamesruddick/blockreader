import type { ButtonHTMLAttributes } from 'react';

type Look = 'primary' | 'plain' | 'quiet' | 'choice';

const LOOKS: Record<Look, string> = {
  primary: 'bg-ink text-paper border-ink hover:opacity-85',
  plain: 'border-edge bg-paper hover:bg-shade active:bg-shade-strong aria-pressed:bg-ink aria-pressed:text-paper aria-pressed:border-ink',
  choice: 'border-transparent text-faint hover:text-ink aria-pressed:bg-ink aria-pressed:text-paper',
  quiet: 'border-transparent hover:bg-shade active:bg-shade-strong',
};

/** Shared by buttons and by links that look like buttons. */
export const buttonClass = (look: Look = 'plain') =>
  `inline-flex min-h-11 min-w-11 items-center justify-center gap-2 rounded-md border px-3.5 py-2 text-sm font-medium no-underline transition-colors duration-150 disabled:cursor-default disabled:opacity-60 ${LOOKS[look]}`;

export function Button({ look, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { look?: Look }) {
  return <button type="button" className={`${buttonClass(look)} ${className}`} {...rest} />;
}
