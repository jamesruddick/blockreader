import { useState } from 'react';

interface Props {
  id: number | string;
  /** Says which image this is, such as "Block 900". */
  where: string;
  large?: boolean;
}

/** An image from the chain, shown in full. */
export function Picture({ id, where, large = false }: Props) {
  const [failed, setFailed] = useState(false);
  const box = large ? 'min-h-56 w-full max-w-2xl' : 'size-24 sm:size-28';
  const fit = large ? 'max-h-[70vh] w-full min-h-56' : 'size-full';

  if (failed) {
    return (
      <p className={`flex ${box} shrink-0 items-center justify-center rounded-lg bg-shade p-2 text-center text-xs text-faint`}>
        {large ? 'This image cannot be shown. You can still download it.' : 'Cannot Be Shown'}
      </p>
    );
  }
  return (
    <div className={`flex ${box} shrink-0 items-center justify-center overflow-hidden rounded-lg bg-shade`}>
      <img src={`/api/images/${id}`} alt={`From ${where}`} loading="lazy" className={`${fit} object-contain`} onError={() => setFailed(true)} />
    </div>
  );
}
