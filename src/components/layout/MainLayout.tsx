import { useState, useEffect, useLayoutEffect, useRef } from 'react';
import { Outlet, useLocation, useNavigate } from 'react-router-dom';
import { Menu, Search, Moon, Sun } from 'lucide-react';
import { Sidebar } from './Sidebar';
import { CommandPalette } from './CommandPalette';
import { BackgroundTaskIndicator } from './BackgroundTaskIndicator';
import { KeepAlivePages, isKeepAlivePath } from './KeepAlivePages';
import { UpdateDialog } from '@/components/UpdateDialog';
import { checkForUpdates, loadUpdateSettings, updateLastCheckTime } from '@/lib/updater';
import { useDarkMode } from '@/hooks/use-dark-mode';
import { useDataUpdateStatusStore } from '@/stores/data-update-status-store';
import { useAppUpdateStatusStore } from '@/stores/app-update-status-store';
import { useEmbedOverlayStore } from '@/stores/embed-overlay-store';

export function MainLayout() {
  const [collapsed, setCollapsed] = useState(() => localStorage.getItem('lt-sidebar-collapsed') === '1');
  const [mobileOpen, setMobileOpen] = useState(false);
  const [commandOpen, setCommandOpen] = useState(false);
  const [autoUpdateOpen, setAutoUpdateOpen] = useState(false);
  const promptedVersion = useRef<string | null>(null);
  const contentRef = useRef<HTMLElement>(null);
  const scrollPositionsRef = useRef<Record<string, number>>({});
  const { isDark, toggleDarkMode } = useDarkMode();
  const navigate = useNavigate();
  const location = useLocation();
  const prevPathRef = useRef(location.pathname);

  useLayoutEffect(() => {
    const el = contentRef.current;
    if (!el) return;
    const prevPath = prevPathRef.current;
    if (prevPath !== location.pathname) {
      scrollPositionsRef.current[prevPath] = el.scrollTop;
      prevPathRef.current = location.pathname;
      el.scrollTop = scrollPositionsRef.current[location.pathname] ?? 0;
    }
  }, [location.pathname]);

  const setOverlayBlocked = useEmbedOverlayStore((s) => s.setOverlayBlocked);
  useEffect(() => {
    setOverlayBlocked('main-overlay', commandOpen || autoUpdateOpen || mobileOpen);
  }, [commandOpen, autoUpdateOpen, mobileOpen, setOverlayBlocked]);
  useEffect(() => () => setOverlayBlocked('main-overlay', false), [setOverlayBlocked]);

  useEffect(() => { localStorage.setItem('lt-sidebar-collapsed', collapsed ? '1' : '0'); }, [collapsed]);
  useEffect(() => { setMobileOpen(false); }, [location.pathname]);
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault(); event.stopPropagation(); setCommandOpen(x => !x);
      } else if (event.key === 'Escape') setCommandOpen(false);
    };
    window.addEventListener('keydown', handler, true);
    return () => window.removeEventListener('keydown', handler, true);
  }, []);
  useEffect(() => {
    let active = true;
    let checking = false;
    const check = async () => {
      if (!active || checking) return;
      checking = true;
      try {
        const cfg = await loadUpdateSettings();
        if (!active || !cfg.auto_check) return;
        const elapsed = (Math.floor(Date.now() / 1000) - cfg.last_check_time) / 3600;
        if (elapsed < (cfg.check_interval_hours || 24)) return;
        const info = await checkForUpdates();
        if (!active) return;
        await updateLastCheckTime();
        // 无论是否有更新都回填，供侧边栏「应用更新」绿点与 tooltip 使用。
        useAppUpdateStatusStore.getState().setUpdateStatus(info);
        if (info.has_update && promptedVersion.current !== info.latest_version) {
          promptedVersion.current = info.latest_version;
          setAutoUpdateOpen(true);
        }
      } catch (error) {
        // Keep the previous successful check timestamp, allowing retry.
        console.error('自动检查更新失败:', error);
      } finally {
        checking = false;
      }
    };
    const initial = window.setTimeout(() => { void check(); }, 3000);
    // Also check while the application stays open, respecting persisted intervals.
    const periodic = window.setInterval(() => { void check(); }, 60 * 60 * 1000);
    return () => {
      active = false;
      window.clearTimeout(initial);
      window.clearInterval(periodic);
    };
  }, []);

  // 数据维护绿点：启动后静默检查远程数据库（关税 / 禁运清单）是否有更新，此后每小时复查。
  const checkDataUpdates = useDataUpdateStatusStore((s) => s.checkAll);
  useEffect(() => {
    const initial = window.setTimeout(() => { void checkDataUpdates(); }, 1500);
    const periodic = window.setInterval(() => { void checkDataUpdates(); }, 60 * 60 * 1000);
    return () => {
      window.clearTimeout(initial);
      window.clearInterval(periodic);
    };
  }, [checkDataUpdates]);

  return (
    <div className="lt-app">
      {mobileOpen && <button className="lt-mobile-scrim" type="button" onClick={() => setMobileOpen(false)} aria-label="关闭导航"/>}
      <div className={['lt-sidebar-host', mobileOpen ? 'lt-sidebar-host--open' : ''].join(' ')}>
        <Sidebar collapsed={collapsed && !mobileOpen} onToggle={() => setCollapsed(x => !x)}
          onNavigate={() => setMobileOpen(false)}/>
      </div>
      <div className="lt-main">
        <header className="lt-topbar">
          <button type="button" className="lt-icon-button lt-mobile-menu" aria-label="展开导航" onClick={() => setMobileOpen(true)}><Menu size={20}/></button>
          <button type="button" className="lt-top-search" onClick={() => setCommandOpen(true)}>
            <Search size={17}/><span>搜索工具、查询 HS Code、快速打开功能…</span><kbd>Ctrl K</kbd>
          </button>
          <div className="lt-top-actions">
            <BackgroundTaskIndicator />
            <span className="lt-local-note"><i/>本地桌面工具</span>
            <button type="button" className="lt-icon-button" title={isDark ? '切换到浅色模式' : '切换到深色模式'}
              onClick={toggleDarkMode}>{isDark ? <Sun size={18}/> : <Moon size={18}/>}</button>
            <button type="button" className="lt-avatar" title="偏好设置" onClick={() => navigate('/settings')}>L</button>
          </div>
        </header>
        <main className="lt-content" id="main-content" ref={contentRef}>
          <KeepAlivePages />
          {!isKeepAlivePath(location.pathname) && <Outlet />}
        </main>
      </div>
      <CommandPalette open={commandOpen} onClose={() => setCommandOpen(false)}/>
      <UpdateDialog open={autoUpdateOpen} onOpenChange={setAutoUpdateOpen} autoCheck/>
    </div>
  );
}
