import { useEffect, useState } from 'react';
import type { ComponentType } from 'react';
import { useLocation } from 'react-router-dom';
import { PageActiveContext } from './PageActiveContext';
import { AltaPage } from '@/features/alta/AltaPage';
import { CbmPage } from '@/features/cbm/CbmPage';
import { ExcelPage } from '@/features/excel/ExcelPage';
import { ExchangePage } from '@/features/exchange/ExchangePage';
import { RevCalPage } from '@/features/revcal/RevCalPage';
import { TaxPage } from '@/features/tax/TaxPage';
import { TextToolsPage } from '@/features/text-tools/TextToolsPage';
import { TrackingPage } from '@/features/tracking/TrackingPage';
import { TranslatePage } from '@/features/translate/TranslatePage';

interface KeepAliveEntry {
  path: string;
  Component: ComponentType;
  fullHeight?: boolean;
}

const KEEP_ALIVE_PAGES: KeepAliveEntry[] = [
  { path: '/revcal', Component: RevCalPage },
  { path: '/tracking', Component: TrackingPage, fullHeight: true },
  { path: '/tax', Component: TaxPage },
  { path: '/alta', Component: AltaPage },
  { path: '/cbm', Component: CbmPage },
  { path: '/excel', Component: ExcelPage },
  { path: '/translate', Component: TranslatePage, fullHeight: true },
  { path: '/text-tools', Component: TextToolsPage },
  { path: '/exchange', Component: ExchangePage },
];

const KEEP_ALIVE_PATH_SET = new Set(KEEP_ALIVE_PAGES.map((entry) => entry.path));

export function isKeepAlivePath(pathname: string): boolean {
  return KEEP_ALIVE_PATH_SET.has(pathname);
}

/**
 * Lazily mounts visited tool pages and keeps them alive (hidden via CSS)
 * so switching routes never drops in-progress tasks, form inputs, or results.
 */
export function KeepAlivePages() {
  const { pathname } = useLocation();
  const [visited, setVisited] = useState<string[]>(() =>
    isKeepAlivePath(pathname) ? [pathname] : [],
  );

  useEffect(() => {
    if (!isKeepAlivePath(pathname)) return;
    setVisited((prev) => (prev.includes(pathname) ? prev : [...prev, pathname]));
  }, [pathname]);

  const activeSet = new Set(visited);
  if (isKeepAlivePath(pathname)) {
    activeSet.add(pathname);
  }

  return (
    <>
      {KEEP_ALIVE_PAGES.map((entry) => {
        if (!activeSet.has(entry.path)) return null;
        const isActive = pathname === entry.path;
        return (
          <div
            key={entry.path}
            className={
              isActive
                ? entry.fullHeight
                  ? 'lt-keepalive-pane lt-keepalive-pane--full'
                  : 'lt-keepalive-pane'
                : 'hidden'
            }
            aria-hidden={!isActive}
          >
            <PageActiveContext.Provider value={isActive}>
              <entry.Component />
            </PageActiveContext.Provider>
          </div>
        );
      })}
    </>
  );
}
