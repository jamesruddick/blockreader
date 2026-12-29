import type { ButtonHTMLAttributes } from 'react';

type Look = 'primary' | 'plain' | 'quiet' | 'choice' | 'chip';

const PLAIN =
  'border-line-strong bg-paper shadow-xs hover:border-edge hover:bg-shade active:bg-shade-strong aria-pressed:bg-ink aria-pressed:text-paper aria-pressed:border-ink aria-pressed:shadow-sm';

const LOOKS: Record<Look, string> = {
  primary: 'bg-ink text-paper border-ink shadow-sm hover:opacity-88 active:opacity-80',
  plain: PLAIN,
  choice: 'border-transparent text-faint hover:text-ink aria-pressed:bg-ink aria-pressed:text-paper',
  quiet: 'border-transparent hover:bg-shade active:bg-shade-strong',
  chip: PLAIN,
};

/** Chips are rounder and narrower, so a row of them fits on a phone. */
const shape = (look: Look) => (look === 'chip' ? 'gap-1.5 rounded-full px-2.5 sm:px-3' : 'gap-2 rounded-lg px-3.5');

/** Shared by buttons and by links that look like buttons. */
export const buttonClass = (look: Look = 'plain') =>
  `inline-flex min-h-11 min-w-11 items-center justify-center ${shape(look)} border py-2 text-sm font-medium no-underline transition-[color,background-color,border-color,box-shadow,opacity] duration-150 disabled:cursor-default disabled:opacity-60 ${LOOKS[look]}`;

export function Button({ look, className = '', ...rest }: ButtonHTMLAttributes<HTMLButtonElement> & { look?: Look }) {
  return <button type="button" className={`${buttonClass(look)} ${className}`} {...rest} />;
}
