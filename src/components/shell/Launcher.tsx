import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Calculator, Command, CornerDownLeft, Search } from 'lucide-react';
import { APP_CATALOG, useOnyx } from '../../context/OnyxContext';

interface LauncherRow {
  id: string;
  label: string;
  subtitle: string;
  category: string;
  run: () => void;
}

function tryEvalMath(raw: string): string | null {
  const cleaned = raw.trim();
  if (!cleaned || !/^[0-9+\-*/().\s%^]+$/.test(cleaned)) return null;
  if (!/[+\-*/^%]/.test(cleaned)) return null;
  try {
    const expr = cleaned.replace(/\^/g, '**');
    const result = Function(`"use strict"; return (${expr});`)();
    if (typeof result === 'number' && Number.isFinite(result)) {
      return Number(result.toFixed(8)).toString();
    }
    return null;
  } catch {
    return null;
  }
}

export const Launcher: React.FC = () => {
  const {
    launcherOpen,
    closeLauncher,
    launchApp,
    theme,
    setDarkMode,
    setProfile,
    cycleLayoutMode,
    lockSession,
    pushNotification,
  } = useOnyx();

  const [query, setQuery] = useState('');
  const [selectedIndex, setSelectedIndex] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (launcherOpen) {
      setQuery('');
      setSelectedIndex(0);
      window.setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [launcherOpen]);

  const rows = useMemo<LauncherRow[]>(() => {
    const mathVal = tryEvalMath(query);
    const items: LauncherRow[] = [];

    if (mathVal !== null) {
      items.push({
        id: 'calc-result',
        label: `= ${mathVal}`,
        subtitle: `Evaluate ${query.trim()} and copy result`,
        category: 'Calculator',
        run: () => {
          navigator.clipboard?.writeText(mathVal).catch(() => {});
          pushNotification('onyx-shell', 'Calculator Result Copied', `${query.trim()} = ${mathVal}`);
          closeLauncher();
        },
      });
    }

    const allStatic: LauncherRow[] = [
      ...APP_CATALOG.map((app) => ({
        id: app.appId,
        label: app.label,
        subtitle: app.description,
        category: app.shortcut,
        run: () => launchApp(app.appId),
      })),
      {
        id: 'cmd-dark',
        label: theme.darkMode ? 'Switch to Light Crystal Mode' : 'Switch to Dark Obsidian Mode',
        subtitle: 'Toggle Matugen HCT theme polarity across all surfaces',
        category: 'System',
        run: () => {
          setDarkMode(!theme.darkMode);
          closeLauncher();
        },
      },
      {
        id: 'cmd-layout',
        label: 'Cycle Compositor Tiling Layout',
        subtitle: 'Switch between BSP, Master-Stack, and Floating layouts',
        category: 'Compositor',
        run: () => {
          cycleLayoutMode();
          closeLauncher();
        },
      },
      {
        id: 'cmd-gaming',
        label: 'Activate Gaming Profile',
        subtitle: 'Set performance CPU governor and low-latency Gaming HUD glass',
        category: 'Profile',
        run: () => {
          setProfile('gaming');
          closeLauncher();
        },
      },
      {
        id: 'cmd-dev',
        label: 'Activate Dev / AI Profile',
        subtitle: 'Balanced schedutil governor tuned for compilation & Ollama',
        category: 'Profile',
        run: () => {
          setProfile('dev-ai');
          closeLauncher();
        },
      },
      {
        id: 'cmd-silent',
        label: 'Activate Silent Profile',
        subtitle: 'Powersave governor with reduced GPU power limit',
        category: 'Profile',
        run: () => {
          setProfile('silent');
          closeLauncher();
        },
      },
      {
        id: 'cmd-lock',
        label: 'Lock Session',
        subtitle: 'Engage ext-session-lock-v1 frosted lockscreen (Alt+L)',
        category: 'Session',
        run: () => lockSession(),
      },
    ];

    const q = query.trim().toLowerCase();
    const filtered = q
      ? allStatic.filter(
          (row) =>
            row.label.toLowerCase().includes(q) ||
            row.subtitle.toLowerCase().includes(q) ||
            row.category.toLowerCase().includes(q)
        )
      : allStatic;

    return [...items, ...filtered].slice(0, 9);
  }, [
    closeLauncher,
    cycleLayoutMode,
    launchApp,
    lockSession,
    pushNotification,
    query,
    setDarkMode,
    setProfile,
    theme.darkMode,
  ]);

  if (!launcherOpen) return null;

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      setSelectedIndex((i) => (rows.length ? (i + 1) % rows.length : 0));
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      setSelectedIndex((i) => (rows.length ? (i - 1 + rows.length) % rows.length : 0));
    } else if (e.key === 'Enter' && rows[selectedIndex]) {
      e.preventDefault();
      rows[selectedIndex].run();
    }
  };

  return (
    <div
      onClick={closeLauncher}
      className="fixed inset-0 z-50 flex items-start justify-center pt-24 bg-black/35 backdrop-blur-xs"
    >
      <div
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl mx-4 onyx-glass-elevated overflow-hidden"
        style={{ color: theme.onSurface }}
      >
        <div
          className="flex items-center gap-3 px-4 py-3.5 border-b"
          style={{ borderColor: theme.outline }}
        >
          <Search className="w-4 h-4 opacity-65 shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIndex(0);
            }}
            onKeyDown={handleKeyDown}
            placeholder="Search Onyx apps, system actions, or calculate (e.g. 1440 / 16)..."
            className="flex-1 bg-transparent outline-none text-sm"
            style={{ color: theme.onSurface }}
          />
          <span
            className="text-[11px] font-mono opacity-60 shrink-0"
            style={{ color: theme.onSurfaceVariant }}
          >
            ESC
          </span>
        </div>

        <div className="max-h-96 overflow-y-auto p-2 flex flex-col gap-0.5">
          {rows.length === 0 ? (
            <div
              className="py-8 text-center text-xs"
              style={{ color: theme.onSurfaceVariant }}
            >
              No matching apps or commands for "{query}"
            </div>
          ) : (
            rows.map((row, idx) => {
              const selected = idx === selectedIndex;
              return (
                <button
                  key={row.id}
                  onMouseEnter={() => setSelectedIndex(idx)}
                  onClick={row.run}
                  className="w-full flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl text-left transition-colors cursor-pointer"
                  style={{
                    backgroundColor: selected ? theme.primaryContainer : 'transparent',
                    color: selected ? theme.onPrimaryContainer : theme.onSurface,
                  }}
                >
                  <div className="flex items-center gap-3 min-w-0">
                    {row.id === 'calc-result' ? (
                      <Calculator className="w-4 h-4 shrink-0" />
                    ) : (
                      <Command className="w-4 h-4 opacity-70 shrink-0" />
                    )}
                    <div className="min-w-0">
                      <div className="text-sm font-medium truncate">{row.label}</div>
                      <div className="text-xs opacity-70 truncate">{row.subtitle}</div>
                    </div>
                  </div>
                  <div className="flex items-center gap-2 shrink-0 text-xs font-mono opacity-70">
                    <span>{row.category}</span>
                    {selected && <CornerDownLeft className="w-3.5 h-3.5" />}
                  </div>
                </button>
              );
            })
          )}
        </div>
      </div>
    </div>
  );
};
