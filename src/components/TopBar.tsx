import React, { useEffect, useState } from 'react';
import { Lock, SlidersHorizontal } from 'lucide-react';
import type { GraphicsBackendMode, MatugenPalette, PerformanceProfile } from '../types/os';

interface TopBarProps {
  activeWorkspace: number;
  onSelectWorkspace: (ws: number) => void;
  activeAppTitle: string | null;
  profile: PerformanceProfile;
  graphicsMode: GraphicsBackendMode;
  palette: MatugenPalette;
  onToggleControlCenter: () => void;
  onLockScreen: () => void;
}

export const TopBar: React.FC<TopBarProps> = ({
  activeWorkspace,
  onSelectWorkspace,
  activeAppTitle,
  profile,
  graphicsMode,
  palette,
  onToggleControlCenter,
  onLockScreen,
}) => {
  const [now, setNow] = useState(() => new Date());

  useEffect(() => {
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, []);

  const formattedDate = now.toLocaleDateString('fr-CH', {
    weekday: 'short',
    day: '2-digit',
    month: 'short',
  });
  const formattedTime = now.toLocaleTimeString('fr-CH', {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });

  const profileLabel =
    profile === 'gaming' ? 'Gaming' : profile === 'dev-ai' ? 'Dev-AI' : 'Silent';
  const glLabel = graphicsMode === 'vm-llvmpipe' ? 'llvmpipe SW-GL' : 'DRM/KMS';

  return (
    <header className="fixed top-3 left-4 right-4 z-40 h-10 px-4 rounded-xl liquid-glass flex items-center justify-between gap-8 select-none">
      {/* Zone 1: Brand & Workspaces */}
      <div className="flex items-center gap-5 min-w-0">
        <span className="text-sm font-semibold tracking-tight text-white whitespace-nowrap shrink-0">
          FurrytiesOS
        </span>
        <nav aria-label="Workspaces" className="flex items-center gap-1">
          {[1, 2, 3, 4, 5].map((ws) => {
            const isActive = ws === activeWorkspace;
            return (
              <button
                key={ws}
                type="button"
                onClick={() => onSelectWorkspace(ws)}
                className={`h-7 min-w-7 px-2 rounded-md text-xs font-medium tabular-nums transition-colors duration-150 whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-offset-1 focus-visible:outline-white ${
                  isActive
                    ? 'text-slate-950 font-semibold'
                    : 'text-slate-300 hover:text-white hover:bg-white/10'
                }`}
                style={isActive ? { backgroundColor: palette.primary } : undefined}
              >
                {ws}
              </button>
            );
          })}
        </nav>
      </div>

      {/* Zone 2: Focused App & Swiss Clock */}
      <div className="hidden md:flex items-center gap-3 text-xs text-slate-200 min-w-0">
        {activeAppTitle && (
          <>
            <span className="font-medium text-white truncate max-w-44">{activeAppTitle}</span>
            <span className="text-slate-500" aria-hidden="true">·</span>
          </>
        )}
        <span className="text-slate-300 capitalize whitespace-nowrap shrink-0">{formattedDate}</span>
        <span className="font-mono tabular-nums text-white font-medium whitespace-nowrap shrink-0">
          {formattedTime}
        </span>
      </div>

      {/* Zone 3: System Summary & Quick Actions */}
      <div className="flex items-center gap-4 shrink-0">
        <div className="hidden lg:flex items-center gap-2 text-xs text-slate-300">
          <span className="whitespace-nowrap">{profileLabel}</span>
          <span className="text-slate-500" aria-hidden="true">·</span>
          <span className="whitespace-nowrap">{glLabel}</span>
          <span className="text-slate-500" aria-hidden="true">·</span>
          <span className="font-mono text-slate-300 whitespace-nowrap">ch-fr</span>
        </div>

        <button
          type="button"
          onClick={onToggleControlCenter}
          className="h-7 px-2.5 rounded-md text-xs font-medium text-slate-100 hover:bg-white/12 transition-colors duration-150 flex items-center gap-1.5 whitespace-nowrap shrink-0 focus-visible:outline-2 focus-visible:outline-white"
          aria-label="Open Control Center"
        >
          <SlidersHorizontal className="w-3.5 h-3.5" style={{ color: palette.primary }} />
          <span>Controls</span>
        </button>

        <button
          type="button"
          onClick={onLockScreen}
          className="h-7 w-7 rounded-md text-slate-300 hover:text-white hover:bg-white/12 transition-colors duration-150 flex items-center justify-center shrink-0 focus-visible:outline-2 focus-visible:outline-white"
          aria-label="Lock Session"
          title="Lock Session (Alt+L)"
        >
          <Lock className="w-3.5 h-3.5" />
        </button>
      </div>
    </header>
  );
};
