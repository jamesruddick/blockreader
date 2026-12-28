import type { Joined } from '@/api/types';
import { usePages } from '@/api/use-pages';
import { JoinedRow } from '@/components/finding-row';
import { ItemList } from '@/components/item-list';
import { PageTitle } from '@/components/page';
import { PreviewNotice } from '@/components/picture';
import { Empty } from '@/components/state';

const idOf = (j: Joined) => j.hash;

export function JoinedPage() {
  const pages = usePages<Joined>('/api/joined', idOf);
  return (
    <>
      <PageTitle title="Joined Items" />
      <p className="mb-6 max-w-prose text-faint">Messages and files that were stored in pieces, put back together.</p>
      <PreviewNotice />
      <ItemList
        pages={pages}
        row={j => <JoinedRow key={j.hash} item={j} />}
        empty={<Empty title="Nothing Joined Yet">Split messages and files appear here once their pieces are found.</Empty>}
      />
    </>
  );
}
