import React, { useEffect, useState } from 'react';
import {
  Bell,
  BellOff,
  Columns2,
  LayoutGrid,
  Search,
  SlidersHorizontal,
  Square,
  Volume2,
  VolumeX,
  Wifi,
  WifiOff,
} from 'lucide-react';
import { useOnyx } from '../../context/OnyxContext';

export const TopBar: React.FC = () => {
  const {
    activeWorkspace,
    setActiveWorkspace,
    layoutMode,
    cycleLayoutMode,
    windows,
    metrics,
    profile,
    volume,
    muted,
    wifiEnabled,
    dndEnabled,
    notifications,
    controlCenterOpen,
    toggleControlCenter,
    notificationsOpen,
    toggleNotifications,
    toggleLauncher,
    launchApp,
    theme,
  } = useOnyx();

  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const focusedWindow = windows.find(
    (w) => w.workspaceId === activeWorkspace && w.focused && !w.minimized
  );
  const unreadCount = notifications.filter((n) => !n.read).length;

  const formattedTime = now.toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
  });
  const formattedDate = now.toLocaleDateString([], {
    weekday: 'short',
    day: '2-digit',
    month: 'short',
  });

  const LayoutIcon =
    layoutMode === 'bsp'
      ? LayoutGrid
      : layoutMode === 'master-stack'
      ? Columns2
      : Square;

  const profileLabel =
    profile === 'gaming' ? 'Gaming' : profile === 'dev-ai' ? 'Dev/AI' : 'Silent';

  return (
    <header className="fixed top-2.5 left-3 right-3 z-40 h-10 flex items-center justify-between gap-4 px-3 onyx-glass rounded-xl">
      {/* Left: Brand + Workspaces + Tiling Layout */}
      <div className="flex items-center gap-3 min-w-0">
        <button
          onClick={toggleLauncher}
          title="Open Application Launcher (Alt+Space)"
          className="flex items-center gap-2 px-2 py-1 rounded-lg hover:bg-white/10 dark:hover:bg-white/10 transition-colors whitespace-nowrap shrink-0 cursor-pointer"
        >
          <span
            className="w-2.5 h-2.5 rounded-sm rotate-45 inline-block shrink-0"
            style={{ backgroundColor: theme.primary }}
          />
          <span className="text-xs font-semibold tracking-tight">Onyx OS</span>
        </button>

        <div className="h-4 w-px bg-current opacity-15 shrink-0" />

        <nav aria-label="Workspaces" className="flex items-center gap-1">
          {[1, 2, 3, 4, 5].map((ws) => {
            const count = windows.filter((w) => w.workspaceId === ws && !w.minimized).length;
            const isActive = activeWorkspace === ws;
            return (
              <button
                key={ws}
                onClick={() => setActiveWorkspace(ws)}
                className="relative h-6 min-w-6 px-2 rounded-md text-xs font-mono font-medium transition-all cursor-pointer whitespace-nowrap shrink-0"
                style={{
                  backgroundColor: isActive ? theme.primaryContainer : 'transparent',
                  color: isActive ? theme.onPrimaryContainer : theme.onSurfaceVariant,
                }}
              >
                {ws}
                {count > 0 && !isActive && (
                  <span
                    className="absolute bottom-0.5 left-1/2 -translate-x-1/2 w-1 h-1 rounded-full"
                    style={{ backgroundColor: theme.primary }}
                  />
                )}
              </button>
            );
          })}
        </nav>

        <button
          onClick={cycleLayoutMode}
          title={`Compositor layout: ${layoutMode} (click to cycle)`}
          className="hidden sm:flex items-center gap-1.5 px-2 py-1 rounded-md text-xs hover:bg-white/10 transition-colors cursor-pointer whitespace-nowrap shrink-0"
          style={{ color: theme.onSurfaceVariant }}
        >
          <LayoutIcon className="w-3.5 h-3.5" />
          <span className="capitalize">{layoutMode}</span>
        </button>
      </div>

      {/* Center: Active Window Title / Search trigger */}
      <button
        onClick={toggleLauncher}
        className="hidden md:flex items-center gap-2 px-3 py-1 rounded-lg hover:bg-white/10 transition-colors max-w-sm truncate cursor-pointer"
        style={{ color: theme.onSurface }}
      >
        <Search className="w-3.5 h-3.5 opacity-60 shrink-0" />
        <span className="text-xs font-medium truncate">
          {focusedWindow ? focusedWindow.title : 'Onyx OS Desktop — Alt+Space to search'}
        </span>
      </button>

      {/* Right: Telemetry + Profile + System Controls + Clock */}
      <div className="flex items-center gap-2 shrink-0">
        <button
          onClick={() => launchApp('onyx-monitor')}
          title="Open System Monitor"
          className="hidden lg:flex items-center gap-3 px-2.5 py-1 rounded-lg hover:bg-white/10 transition-colors text-xs font-mono tabular-nums cursor-pointer whitespace-nowrap shrink-0"
          style={{ color: theme.onSurfaceVariant }}
        >
          <span>
            CPU <strong style={{ color: theme.onSurface }}>{metrics.cpuTotalPercent.toFixed(0)}%</strong>
          </span>
          <span aria-hidden="true">·</span>
          <span>
            RAM{' '}
            <strong style={{ color: theme.onSurface }}>
              {metrics.ramUsedGiB.toFixed(1)}G
            </strong>
          </span>
          <span aria-hidden="true">·</span>
          <span>{profileLabel}</span>
        </button>

        <button
          onClick={toggleNotifications}
          aria-label="Toggle Notifications"
          className="relative flex items-center gap-1.5 px-2 py-1 rounded-lg hover:bg-white/10 transition-colors text-xs cursor-pointer whitespace-nowrap shrink-0"
          style={{
            backgroundColor: notificationsOpen ? theme.primaryContainer : 'transparent',
            color: notificationsOpen ? theme.onPrimaryContainer : theme.onSurface,
          }}
        >
          {dndEnabled ? <BellOff className="w-3.5 h-3.5" /> : <Bell className="w-3.5 h-3.5" />}
          {unreadCount > 0 && !dndEnabled && (
            <span className="font-mono text-[11px] font-semibold">{unreadCount}</span>
          )}
        </button>

        <button
          onClick={toggleControlCenter}
          aria-label="Toggle Control Center"
          className="flex items-center gap-2 px-2.5 py-1 rounded-lg hover:bg-white/10 transition-colors text-xs cursor-pointer whitespace-nowrap shrink-0"
          style={{
            backgroundColor: controlCenterOpen ? theme.primaryContainer : 'transparent',
            color: controlCenterOpen ? theme.onPrimaryContainer : theme.onSurface,
          }}
        >
          {wifiEnabled ? <Wifi className="w-3.5 h-3.5" /> : <WifiOff className="w-3.5 h-3.5 opacity-60" />}
          {muted ? (
            <VolumeX className="w-3.5 h-3.5 opacity-60" />
          ) : (
            <Volume2 className="w-3.5 h-3.5" />
          )}
          <span className="font-mono tabular-nums hidden sm:inline">
            {muted ? '0%' : `${Math.round(volume * 100)}%`}
          </span>
          <SlidersHorizontal className="w-3.5 h-3.5 opacity-75" />
        </button>

        <div
          className="flex items-center gap-2 pl-2 border-l border-current/15 text-xs font-mono tabular-nums whitespace-nowrap shrink-0"
          style={{ color: theme.onSurface }}
        >
          <span className="hidden sm:inline opacity-75">{formattedDate}</span>
          <span className="font-semibold">{formattedTime}</span>
        </div>
      </div>
    </header>
  );
};
