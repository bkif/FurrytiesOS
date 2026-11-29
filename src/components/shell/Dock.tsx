import React, { useState } from 'react';
import {
  Activity,
  Bot,
  Code2,
  FolderOpen,
  Package,
  Settings,
  Terminal,
} from 'lucide-react';
import { APP_CATALOG, useOnyx } from '../../context/OnyxContext';
import type { AppId } from '../../types/onyx';

const APP_ICONS: Record<AppId, React.ComponentType<{ className?: string }>> = {
  'onyx-term': Terminal,
  'onyx-files': FolderOpen,
  'onyx-code': Code2,
  'onyx-monitor': Activity,
  'onyx-pkg': Package,
  'onyx-ai': Bot,
  'onyx-settings': Settings,
};

export const Dock: React.FC = () => {
  const { windows, launchApp, theme } = useOnyx();
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null);

  return (
    <nav
      aria-label="Application Dock"
      className="fixed bottom-3 left-1/2 -translate-x-1/2 z-40 flex items-end gap-1.5 px-3 py-2 onyx-glass rounded-2xl"
      onMouseLeave={() => setHoveredIdx(null)}
    >
      {APP_CATALOG.map((app, index) => {
        const Icon = APP_ICONS[app.appId];
        const runningWindows = windows.filter((w) => w.appId === app.appId);
        const isRunning = runningWindows.length > 0;
        const isFocused = runningWindows.some((w) => w.focused && !w.minimized);

        const dist = hoveredIdx === null ? 99 : Math.abs(hoveredIdx - index);
        const scale = dist === 0 ? 1.18 : dist === 1 ? 1.08 : 1;
        const lift = dist === 0 ? -6 : dist === 1 ? -2 : 0;

        return (
          <div key={app.appId} className="relative flex flex-col items-center">
            {hoveredIdx === index && (
              <div
                className="pointer-events-none absolute -top-10 px-2.5 py-1 rounded-lg text-xs font-medium whitespace-nowrap onyx-glass-elevated"
                style={{ color: theme.onSurface }}
              >
                {app.label}
              </div>
            )}

            <button
              onClick={() => launchApp(app.appId)}
              onMouseEnter={() => setHoveredIdx(index)}
              aria-label={`Launch ${app.label}`}
              className="w-11 h-11 rounded-xl flex items-center justify-center transition-transform duration-150 ease-out cursor-pointer"
              style={{
                transform: `translateY(${lift}px) scale(${scale})`,
                backgroundColor: isFocused
                  ? theme.primaryContainer
                  : theme.darkMode
                  ? 'rgba(255,255,255,0.08)'
                  : 'rgba(15,23,42,0.06)',
                color: isFocused ? theme.onPrimaryContainer : theme.onSurface,
                border: `1px solid ${
                  isFocused ? theme.primary : 'rgba(255,255,255,0.1)'
                }`,
              }}
            >
              <Icon className="w-5 h-5" />
            </button>

            <span
              className="mt-1 h-1 rounded-full transition-all"
              style={{
                width: isFocused ? 16 : isRunning ? 6 : 0,
                backgroundColor: isFocused ? theme.primary : theme.onSurfaceVariant,
                opacity: isRunning ? 1 : 0,
              }}
            />
          </div>
        );
      })}
    </nav>
  );
};
