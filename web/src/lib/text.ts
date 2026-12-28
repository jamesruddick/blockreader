export type Part = { text: string } | { mark: string; name: string };

const NAMES: Record<number, string> = {
  0: 'null',
  7: 'bell',
  8: 'backspace',
  27: 'escape',
  127: 'delete',
  173: 'soft hyphen',
  1564: 'Arabic letter mark',
  6158: 'Mongolian vowel separator',
  8203: 'zero-width space',
  8204: 'zero-width non-joiner',
  8205: 'zero-width joiner',
  8206: 'left-to-right mark',
  8207: 'right-to-left mark',
  8234: 'left-to-right embedding',
  8235: 'right-to-left embedding',
  8236: 'end of direction change',
  8237: 'left-to-right override',
  8238: 'right-to-left override',
  8288: 'word joiner',
  8294: 'left-to-right isolate',
  8295: 'right-to-left isolate',
  8296: 'first strong isolate',
  8297: 'end of isolate',
  65279: 'zero-width no-break space',
  65533: 'unreadable byte',
};

// Controls (except tab and line breaks), formatting characters, blank fillers and tag characters.
const HIDDEN = /((?![\t\n\r])[\p{Cc}\p{Cf}\u115f\u1160\u3164\uffa0\u{fff0}-\u{fffd}\p{Co}\p{Cs}])\1*/gu;

/** Splits text so that characters nobody can see are named instead of shown. */
export function reveal(text: string): Part[] {
  const parts: Part[] = [];
  let end = 0;
  for (const match of text.matchAll(HIDDEN)) {
    const char = match[1]!;
    // Joiners between emoji belong to the emoji.
    if (char === '\u200d' && match[0].length === 1 && /\p{Extended_Pictographic}\ufe0f?$/u.test(text.slice(Math.max(0, match.index - 3), match.index)))
      continue;
    if (match.index > end) parts.push({ text: text.slice(end, match.index) });
    const code = char.codePointAt(0)!;
    const label = `U+${code.toString(16).toUpperCase().padStart(4, '0')}`;
    const count = match[0].length / char.length;
    const name = NAMES[code] ?? 'invisible character';
    parts.push({ mark: count > 1 ? `${label} ×${count}` : label, name: count > 1 ? `${count} hidden: ${name}` : `Hidden: ${name}` });
    end = match.index + match[0].length;
  }
  if (end < text.length || parts.length === 0) parts.push({ text: text.slice(end) });
  return parts;
}
