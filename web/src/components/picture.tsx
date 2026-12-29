import { useState } from 'react';
import { choosePreviews, usePreviewChoice } from '@/lib/settings';
import { Button } from './button';
import { Icon } from './icon';

/** Asks before the first blurred preview is ever shown. */
export function PreviewNotice() {
  if (usePreviewChoice() !== null) return null;
  return (
    <aside aria-label="Image Previews" className="mb-6 rounded-md bg-shade px-4 py-4">
      <p className="font-semibold">Images stay blurred until you tap them</p>
      <p className="mt-1 max-w-prose text-sm">
        The blockchain can hold disturbing pictures, and a blurred image can still be recognizable. You can change this later in Settings.
      </p>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button look="primary" onClick={() => choosePreviews('on')}>
          Show Blurred Previews
        </Button>
        <Button onClick={() => choosePreviews('off')}>Keep Previews Off</Button>
      </div>
    </aside>
  );
}

interface Props {
  id: number | string;
  /** Says which image this is, such as "Block 900". */
  where: string;
  large?: boolean;
}

/** An image that is only fetched in full after a tap, unless whole images were chosen in Settings. */
export function Picture({ id, where, large = false }: Props) {
  const choice = usePreviewChoice();
  const [tapped, setTapped] = useState<boolean | null>(null);
  const shown = tapped ?? choice === 'images';
  const [failed, setFailed] = useState<'preview' | 'image' | null>(null);
  const box = large ? 'min-h-56 w-full max-w-2xl' : 'size-24 sm:size-28';
  const fit = large ? 'max-h-[70vh] w-full min-h-56' : 'size-full';

  if (failed === 'image') {
    return (
      <p className={`flex ${box} items-center justify-center rounded-md bg-shade p-2 text-center text-xs text-faint`}>
        {large ? 'This image cannot be shown. You can still download it.' : 'Cannot Be Shown'}
      </p>
    );
  }
  return (
    <button
      type="button"
      aria-label={`${shown ? 'Hide' : 'Show'} Image From ${where}`}
      onClick={() => setTapped(!shown)}
      className={`relative flex ${box} shrink-0 items-center justify-center overflow-hidden rounded-md bg-shade`}>
      {shown ? (
        <img src={`/api/images/${id}`} alt="" loading="lazy" className={`${fit} object-contain`} onError={() => setFailed('image')} />
      ) : (
        <>
          {(choice === 'on' || choice === 'images') && !failed && (
            <img src={`/api/images/${id}/preview`} alt="" loading="lazy" className={`${fit} object-cover`} onError={() => setFailed('preview')} />
          )}
          <span className="absolute inset-x-1.5 bottom-1.5 flex items-center justify-center gap-1.5 rounded-sm bg-paper px-1.5 py-1 text-xs font-semibold">
            <Icon name="image" className="size-4" />
            {large ? 'Show Image' : 'Show'}
          </span>
        </>
      )}
    </button>
  );
}
