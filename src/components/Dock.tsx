import React from 'react';
import {
  Activity,
  FolderOpen,
  LayoutGrid,
  Power,
  Settings,
  Terminal,
} from 'lucide-react';
import type { AppId, MatugenPalette, WindowState } from '../types/os';

interface DockProps {
  windows: Record<AppId, WindowState>;
  focusedApp: AppId | null;
  palette: MatugenPalette;
  onOpenApp: (id: AppId) => void;
  onToggleLauncher: () => void;
  onReplayBoot: () => void;
}

const DOCK_APPS: Array<{
  id: AppId;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  { id: 'settings', label: 'Settings', icon: Settings },
  { id: 'terminal', label: 'Terminal', icon: Terminal },
  { id: 'monitor', label: 'Monitor', icon: Activity },
  { id: 'files', label: 'Files', icon: FolderOpen },
];

export const Dock: React.FC<DockProps> = ({
  windows,
  focusedApp,
  palette,
  onOpenApp,
  onToggleLauncher,
  onReplayBoot,
}) => {
  return (
    <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-40">
      <nav
        aria-label="Application Dock"
        className="liquid-glass rounded-2xl px-3 py-2 flex items-center gap-2"
      >
        <button
          type="button"
          onClick={onToggleLauncher}
          title="Application Launcher (Alt+Space)"
          aria-label="Application Launcher"
          className="group relative h-11 w-11 rounded-xl flex items-center justify-center text-slate-200 hover:text-white hover:bg-white/12 transition-transform duration-150 hover:-translate-y-0.5 focus-visible:outline-2 focus-visible:outline-white"
        >
          <LayoutGrid className="w-5 h-5" />
        </button>

        <div className="w-px h-6 bg-white/15 mx-0.5" aria-hidden="true" />

        {DOCK_APPS.map(({ id, label, icon: Icon }) => {
          const win = windows[id];
          const isFocused = focusedApp === id && win.isOpen && !win.isMinimized;
          return (
            <button
              key={id}
              type="button"
              onClick={() => onOpenApp(id)}
              title={label}
              aria-label={label}
              className={`group relative h-11 px-3 rounded-xl flex items-center gap-2 text-xs font-medium transition-all duration-150 hover:-translate-y-0.5 whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-white ${
                isFocused
                  ? 'text-white bg-white/16'
                  : 'text-slate-200 hover:text-white hover:bg-white/10'
              }`}
            >
              <Icon className="w-4 h-4 shrink-0" />
              <span className="hidden sm:inline">{label}</span>
              {win.isOpen && (
                <span
                  aria-hidden="true"
                  className="absolute bottom-1 left-1/2 -translate-x-1/2 h-0.5 w-4 rounded-full"
                  style={{ backgroundColor: isFocused ? palette.primary : 'rgba(255,255,255,0.45)' }}
                />
              )}
            </button>
          );
        })}

        <div className="w-px h-6 bg-white/15 mx-0.5" aria-hidden="true" />

        <button
          type="button"
          onClick={onReplayBoot}
          title="Replay Live ISO Boot Sequence"
          aria-label="Replay Live ISO Boot Sequence"
          className="h-11 px-3 rounded-xl flex items-center gap-2 text-xs font-medium text-slate-300 hover:text-white hover:bg-white/10 transition-transform duration-150 hover:-translate-y-0.5 whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-white"
        >
          <Power className="w-4 h-4 shrink-0" />
          <span className="hidden md:inline">Boot Check</span>
        </button>
      </nav>
    </div>
  );
};
