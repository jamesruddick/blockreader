import { useEffect, useRef, useState } from 'react';
import { NavLink, Outlet, useLocation, useNavigationType } from 'react-router';
import { cache } from '@/api/cache';
import { get } from '@/api/client';
import { useStatus } from '@/api/status';
import { useLastSeen } from '@/lib/last-visit';
import { Button, buttonClass } from './button';
import { Icon, type IconName } from './icon';
import { Problem } from './problem';
import { Toast } from './toast';

const GROUPS: [string, string, IconName][][] = [
  [
    ['/', 'Discoveries', 'spark'],
    ['/joined', 'Joined Items', 'link'],
    ['/inscriptions', 'Inscriptions', 'scroll'],
    ['/stamps', 'Stamps', 'stamp'],
  ],
  [
    ['/search', 'Search', 'search'],
    ['/new', "What's New", 'bell'],
  ],
  [
    ['/notes', 'Notes', 'bookmark'],
    ['/history', 'History', 'history'],
    ['/settings', 'Settings', 'settings'],
  ],
];

function useNewCount() {
  const height = useStatus(s => s.height);
  const ready = useStatus(s => s.firstScan !== null);
  const since = useLastSeen();
  const [count, setCount] = useState(0);
  useEffect(() => {
    if (!ready || height === null) return;
    if (since >= height) return setCount(0);
    const abort = new AbortController();
    get<{ count: number }>(`/api/new?since=${since}&count=true`, abort.signal)
      .then(r => setCount(r.count))
      .catch(() => {});
    return () => abort.abort();
  }, [ready, height, since]);
  return count;
}

function NewCount({ count }: { count: number }) {
  if (count === 0) return null;
  return (
    <span className="rounded-full bg-marker px-2 text-xs font-bold leading-6 text-marker-ink">
      {count >= 100 ? '99+' : count}
      <span className="sr-only"> new</span>
    </span>
  );
}

function Navigation({ news, onLeave }: { news: number; onLeave?: () => void }) {
  return (
    <nav aria-label="Main" className="flex flex-col gap-5">
      {GROUPS.map(group => (
        <ul key={group[0]![0]} className="flex flex-col gap-0.5">
          {group.map(([to, name, icon]) => (
            <li key={to}>
              <NavLink
                to={to}
                end
                onClick={() => {
                  cache.clear();
                  onLeave?.();
                }}
                className="flex min-h-11 items-center gap-3 rounded-md px-3 text-sm font-medium no-underline hover:bg-shade-strong aria-[current=page]:bg-ink aria-[current=page]:text-paper">
                <Icon name={icon} />
                <span className="flex-1">{name}</span>
                {to === '/new' && <NewCount count={news} />}
              </NavLink>
            </li>
          ))}
        </ul>
      ))}
    </nav>
  );
}

function Brand() {
  return (
    <NavLink to="/" end className="inline-flex min-h-11 items-center gap-2.5 text-lg font-bold tracking-tight no-underline" aria-label="BlockReader Home">
      <img src="/favicon.svg" alt="" className="size-7" />
      BlockReader
    </NavLink>
  );
}

function MobileMenu({ news }: { news: number }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const close = () => dialog.current?.close();
  return (
    <>
      <Button look="quiet" className="relative" aria-haspopup="dialog" onClick={() => dialog.current?.showModal()}>
        <NewCount count={news} />
        <Icon name="menu" />
        <span className="sr-only">Menu</span>
      </Button>
      {/* biome-ignore lint/a11y/useKeyWithClickEvents: Escape already closes a dialog */}
      <dialog
        ref={dialog}
        aria-label="Menu"
        onClick={e => e.target === e.currentTarget && close()}
        className="m-0 ml-auto h-dvh max-h-none w-72 max-w-[85vw] bg-shade text-ink">
        <div className="min-h-full p-3">
          <div className="mb-2 flex justify-end">
            <Button look="quiet" onClick={close}>
              <Icon name="close" />
              <span className="sr-only">Close Menu</span>
            </Button>
          </div>
          <Navigation news={news} onLeave={close} />
        </div>
      </dialog>
    </>
  );
}

/** Starts each newly opened page at the top. Going back is left to the browser. */
function useFreshStart() {
  const { pathname } = useLocation();
  const type = useNavigationType();
  const main = useRef<HTMLElement>(null);
  const first = useRef(pathname);
  // biome-ignore lint/correctness/useExhaustiveDependencies: runs once for each page
  useEffect(() => {
    if (first.current === pathname) return;
    first.current = '';
    if (type === 'POP') return;
    window.scrollTo(0, 0);
    main.current?.focus({ preventScroll: true });
  }, [pathname]);
  return main;
}

export function Layout() {
  const main = useFreshStart();
  const news = useNewCount();
  return (
    <div className="lg:grid lg:grid-cols-[15rem_minmax(0,1fr)]">
      <a href="#main" className={`${buttonClass('primary')} fixed top-2 left-2 z-40 not-focus:sr-only`}>
        Skip to Content
      </a>
      <header className="sticky top-0 z-20 flex items-center justify-between border-b border-line bg-paper py-1.5 pr-1 pl-4 lg:hidden">
        <Brand />
        <div className="flex">
          <NavLink to="/search" className={buttonClass('quiet')}>
            <Icon name="search" />
            <span className="sr-only">Search</span>
          </NavLink>
          <MobileMenu news={news} />
        </div>
      </header>
      <div className="sticky top-0 hidden h-dvh overflow-y-auto bg-shade px-3 py-4 lg:block">
        <div className="mb-5 px-2">
          <Brand />
        </div>
        <Navigation news={news} />
      </div>
      <main id="main" ref={main} tabIndex={-1} className="mx-auto w-full max-w-6xl min-w-0 px-4 pt-6 pb-24 sm:px-6 lg:px-10 lg:pt-8">
        <Problem />
        <Outlet />
      </main>
      <Toast />
    </div>
  );
}
