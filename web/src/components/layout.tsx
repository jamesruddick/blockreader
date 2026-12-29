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

const SIDEBAR = {
  groups: 'gap-6',
  group: '',
  link: 'group min-h-10 gap-3 rounded-lg text-sm font-medium text-faint transition-colors duration-150 hover:bg-shade-strong hover:text-ink aria-[current=page]:bg-paper aria-[current=page]:font-semibold aria-[current=page]:text-ink aria-[current=page]:shadow-sm dark:aria-[current=page]:bg-shade-strong',
  icon: 'text-faint transition-colors duration-150 group-hover:text-ink group-aria-[current=page]:text-ink',
};

const MENU: typeof SIDEBAR = {
  groups: '',
  group: 'border-line not-first:mt-2 not-first:border-t not-first:pt-2',
  link: 'group min-h-12 gap-2.5 rounded-lg text-lg font-medium transition-colors duration-150 hover:bg-shade active:bg-shade-strong aria-[current=page]:bg-shade aria-[current=page]:font-bold',
  icon: 'mx-1 text-faint group-aria-[current=page]:text-ink',
};

function Navigation({ news, look = SIDEBAR, onLeave }: { news: number; look?: typeof SIDEBAR; onLeave?: () => void }) {
  return (
    <nav aria-label="Main" className={`flex flex-col ${look.groups}`}>
      {GROUPS.map(group => (
        <ul key={group[0]![0]} className={`flex flex-col gap-0.5 ${look.group}`}>
          {group.map(([to, name, icon]) => (
            <li key={to}>
              <NavLink
                to={to}
                end
                onClick={() => {
                  cache.clear();
                  onLeave?.();
                }}
                className={`flex items-center px-3 no-underline ${look.link}`}>
                <Icon name={icon} className={`size-5 ${look.icon}`} />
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

function Brand({ onClick, className = '' }: { onClick?: () => void; className?: string }) {
  return (
    <NavLink
      to="/"
      end
      onClick={onClick}
      className={`inline-flex min-h-11 items-center gap-2.5 text-lg font-bold tracking-tight no-underline ${className}`}
      aria-label="BlockReader Home">
      <img src="/favicon.svg" alt="" className="size-7" />
      BlockReader
    </NavLink>
  );
}

/** The page and its menu share this, so the brand and button stay in place when the menu opens. */
const BAR = 'sticky top-0 flex items-center justify-between border-b border-line bg-paper py-1.5 pr-1 pl-4';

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
        className="menu m-0 ml-auto h-dvh max-h-none w-full max-w-none overflow-y-auto overscroll-contain bg-paper text-ink sm:w-96 sm:border-l sm:border-line">
        <div className="min-h-full">
          <div className={`${BAR} z-10`}>
            <Brand onClick={close} className="sm:invisible" />
            <Button look="quiet" onClick={close}>
              <Icon name="close" />
              <span className="sr-only">Close Menu</span>
            </Button>
          </div>
          <div className="px-1 py-3 sm:px-3">
            <Navigation news={news} look={MENU} onLeave={close} />
          </div>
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
      <header className={`${BAR} z-20 lg:hidden`}>
        <Brand />
        <div className="flex">
          <NavLink to="/search" className={buttonClass('quiet')}>
            <Icon name="search" />
            <span className="sr-only">Search</span>
          </NavLink>
          <MobileMenu news={news} />
        </div>
      </header>
      <div className="sticky top-0 hidden h-dvh overflow-y-auto border-r border-line bg-panel px-3 py-4 lg:block">
        <div className="mb-6 px-2">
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
