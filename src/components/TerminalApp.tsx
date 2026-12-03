import React, { useEffect, useRef, useState } from 'react';
import { BUNDLED_WALLPAPERS } from '../data/furrytiesData';
import type {
  GraphicsBackendMode,
  MatugenPalette,
  PerformanceProfile,
  WallpaperItem,
} from '../types/os';

interface TerminalAppProps {
  activeWallpaper: WallpaperItem;
  palette: MatugenPalette;
  profile: PerformanceProfile;
  graphicsMode: GraphicsBackendMode;
  activeWorkspace: number;
  videoPaused: boolean;
  onSelectWallpaper: (wp: WallpaperItem) => void;
  onSetVideoPaused: (paused: boolean) => void;
  onManualSeedChange: (hex: string) => void;
  onSetProfile: (profile: PerformanceProfile) => void;
  onNotify: (title: string, body: string) => void;
}

interface TermLine {
  id: number;
  kind: 'cmd' | 'out' | 'accent';
  text: string;
}

export const TerminalApp: React.FC<TerminalAppProps> = ({
  activeWallpaper,
  palette,
  profile,
  graphicsMode,
  activeWorkspace,
  videoPaused,
  onSelectWallpaper,
  onSetVideoPaused,
  onManualSeedChange,
  onSetProfile,
  onNotify,
}) => {
  const [input, setInput] = useState('');
  const [history, setHistory] = useState<string[]>([]);
  const [histIdx, setHistIdx] = useState(-1);
  const [lines, setLines] = useState<TermLine[]>([
    {
      id: 1,
      kind: 'accent',
      text: 'FurrytiesOS 0.1.0 (x86_64) — Wayland / Liquid Glass Shell · ch-fr',
    },
    {
      id: 2,
      kind: 'out',
      text: 'Type "help" or try "furryties-ctl wallpaper sakura", "furryties-ctl wallpaper aurora", "fastfetch".',
    },
  ]);

  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const nextId = useRef(3);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [lines]);

  const pushLines = (entries: Array<{ kind: TermLine['kind']; text: string }>) => {
    setLines((prev) => [
      ...prev,
      ...entries.map((e) => ({ id: nextId.current++, ...e })),
    ]);
  };

  const runCommand = (raw: string) => {
    const trimmed = raw.trim();
    if (!trimmed) return;
    setHistory((prev) => [trimmed, ...prev]);
    setHistIdx(-1);

    const out: Array<{ kind: TermLine['kind']; text: string }> = [
      { kind: 'cmd', text: `furryties@furryties:~$ ${trimmed}` },
    ];

    const parts = trimmed.split(/\s+/);
    const cmd = parts[0];

    if (cmd === 'clear') {
      setLines([]);
      return;
    } else if (cmd === 'help') {
      out.push(
        { kind: 'accent', text: 'Available commands:' },
        { kind: 'out', text: '  furryties-ctl status                  Inspect daemon, GPU & IPC state' },
        { kind: 'out', text: '  furryties-ctl info                    Show OS & bootloader summary' },
        { kind: 'out', text: '  furryties-ctl mode <gaming|dev-ai|silent>' },
        { kind: 'out', text: '  furryties-ctl wallpaper set <03|default.mp4|sakura|aurora|redpanda|lynx|cafe>' },
        { kind: 'out', text: '  furryties-ctl wallpaper <pause|resume> Control live animated wallpaper' },
        { kind: 'out', text: '  furryties-ctl theme --seed <#RRGGBB>  Override Matugen HCT accent' },
        { kind: 'out', text: '  furryties-ctl notify <title> <body>   Send desktop notification' },
        { kind: 'out', text: '  furryties-ctl workspaces              List active Wayland workspaces' },
        { kind: 'out', text: '  fastfetch | cat /etc/os-release | ls /usr/share/backgrounds/furryties | clear' }
      );
    } else if (cmd === 'fastfetch' || cmd === 'neofetch') {
      out.push(
        { kind: 'accent', text: '  FurrytiesOS Rolling (x86_64)' },
        { kind: 'out', text: `  Kernel      Linux 6.12-arch1-1` },
        { kind: 'out', text: `  Compositor  furryties-compositor (${graphicsMode === 'vm-llvmpipe' ? 'llvmpipe SW-GL' : 'DRM/KMS Atomic'})` },
        { kind: 'out', text: `  Shell       furryties-shell (Liquid Glass + Matugen HCT ${palette.seedHex})` },
        { kind: 'out', text: `  Wallpaper   ${activeWallpaper.systemPath}` },
        { kind: 'out', text: `  Profile     ${profile} · Locale fr_CH.UTF-8 · Keymap ch-fr` },
        { kind: 'out', text: `  IPC Bus     /run/furrytiesd.sock (connected)` }
      );
    } else if (cmd === 'uname') {
      out.push({ kind: 'out', text: 'Linux furryties 6.12.9-arch1-1 #1 SMP PREEMPT_DYNAMIC x86_64 GNU/Linux' });
    } else if (cmd === 'ls') {
      out.push({
        kind: 'out',
        text: BUNDLED_WALLPAPERS.map((w) => w.filename).join('   '),
      });
    } else if (cmd === 'cat' && parts[1] === '/etc/os-release') {
      out.push(
        { kind: 'out', text: 'NAME="FurrytiesOS"' },
        { kind: 'out', text: 'PRETTY_NAME="FurrytiesOS"' },
        { kind: 'out', text: 'ID=furryties' },
        { kind: 'out', text: 'ID_LIKE=arch' },
        { kind: 'out', text: 'BUILD_ID=rolling' }
      );
    } else if (cmd === 'furryties-ctl') {
      const sub = parts[1];
      if (sub === 'status') {
        out.push(
          { kind: 'accent', text: 'furrytiesd.service — active (running)' },
          { kind: 'out', text: `  Socket      /run/furrytiesd.sock` },
          { kind: 'out', text: `  Profile     ${profile}` },
          { kind: 'out', text: `  Renderer    ${graphicsMode === 'vm-llvmpipe' ? 'Mesa llvmpipe (VM software fallback)' : 'Hardware DRM/KMS + GLES3'}` },
          { kind: 'out', text: `  Matugen     ${palette.seedHex} (${palette.toneName})` },
          { kind: 'out', text: `  Wallpaper   ${activeWallpaper.systemPath}` }
        );
      } else if (sub === 'info') {
        out.push(
          { kind: 'out', text: 'OS: FurrytiesOS · License: All Rights Reserved — FurrytiesOS' },
          { kind: 'out', text: 'Boot: UEFI systemd-boot + BIOS syslinux · tty1 autologin (furryties)' },
          { kind: 'out', text: 'Workspace crates: 15 Rust crates (furryties-* / furrytiesd)' }
        );
      } else if (sub === 'workspaces') {
        out.push({
          kind: 'out',
          text: [1, 2, 3, 4, 5]
            .map((w) => (w === activeWorkspace ? `[${w}*]` : ` ${w} `))
            .join('  '),
        });
      } else if (sub === 'mode') {
        const target = parts[2];
        if (target === 'gaming' || target === 'dev-ai' || target === 'silent') {
          onSetProfile(target);
          out.push({ kind: 'accent', text: `Switched furrytiesd power profile to "${target}".` });
        } else {
          out.push({ kind: 'out', text: 'Usage: furryties-ctl mode <gaming|dev-ai|silent>' });
        }
      } else if (sub === 'wallpaper') {
        const subAction = parts[2] ?? '';
        if (subAction === 'pause') {
          onSetVideoPaused(true);
          out.push({ kind: 'accent', text: 'Live wallpaper animation paused.' });
        } else if (subAction === 'resume') {
          onSetVideoPaused(false);
          out.push({ kind: 'accent', text: 'Live wallpaper animation resumed.' });
        } else {
          const arg = (subAction === 'set' ? (parts[3] ?? '') : subAction).toLowerCase();
          const found = arg
            ? BUNDLED_WALLPAPERS.find(
                (w) =>
                  w.id.toLowerCase() === arg ||
                  w.id.toLowerCase().endsWith(arg) ||
                  w.id.toLowerCase().includes(arg) ||
                  w.filename.toLowerCase() === arg ||
                  w.systemPath.toLowerCase() === arg ||
                  (w.animationPreset && w.animationPreset.toLowerCase() === arg)
              )
            : undefined;
          if (found) {
            onSelectWallpaper(found);
            const kindLabel =
              found.kind === 'video'
                ? 'live video'
                : found.kind === 'live-canvas'
                  ? 'live furry canvas'
                  : 'static';
            const isLive = found.kind === 'video' || found.kind === 'live-canvas';
            out.push({
              kind: 'accent',
              text: `Applied ${kindLabel} wallpaper ${found.systemPath} (${videoPaused && isLive ? 'paused' : 'active'}).`,
            });
          } else {
            out.push({
              kind: 'out',
              text: 'Usage: furryties-ctl wallpaper <set <furryties-03.mp4|default.mp4|sakura|aurora|redpanda|lynx|cafe|01|02> | pause | resume>',
            });
          }
        }
      } else if (sub === 'theme' && parts[2] === '--seed' && parts[3]) {
        const hex = parts[3].replace(/^["']|["']$/g, '');
        if (/^#[0-9a-fA-F]{6}$/.test(hex)) {
          onManualSeedChange(hex.toUpperCase());
          out.push({ kind: 'accent', text: `Updated Matugen HCT seed to ${hex.toUpperCase()}.` });
        } else {
          out.push({ kind: 'out', text: 'Invalid hex color. Example: furryties-ctl theme --seed #6FA3DC' });
        }
      } else if (sub === 'notify') {
        const title = parts[2] || 'FurrytiesOS';
        const body = parts.slice(3).join(' ') || 'Notification sent via furryties-ctl.';
        onNotify(title, body);
        out.push({ kind: 'accent', text: `Dispatched notification: "${title}"` });
      } else {
        out.push({ kind: 'out', text: 'Unknown subcommand. Run "help" to list furryties-ctl commands.' });
      }
    } else {
      out.push({ kind: 'out', text: `bash: ${cmd}: command not found (type "help")` });
    }

    pushLines(out);
  };

  return (
    <div
      className="h-full flex flex-col bg-slate-950/75 font-mono text-xs text-slate-200 p-4 cursor-text"
      onClick={() => inputRef.current?.focus()}
    >
      <div ref={scrollRef} className="flex-1 overflow-y-auto space-y-1.5 pr-1">
        {lines.map((line) => (
          <div
            key={line.id}
            className={
              line.kind === 'cmd'
                ? 'text-white font-medium pt-1'
                : line.kind === 'accent'
                  ? 'font-medium'
                  : 'text-slate-300 whitespace-pre-wrap'
            }
            style={line.kind === 'accent' ? { color: palette.primary } : undefined}
          >
            {line.text}
          </div>
        ))}
      </div>

      <form
        className="mt-3 pt-2.5 border-t border-white/10 flex items-center gap-2 shrink-0"
        onSubmit={(e) => {
          e.preventDefault();
          runCommand(input);
          setInput('');
        }}
      >
        <span className="shrink-0 font-medium" style={{ color: palette.primary }}>
          furryties@furryties:~$
        </span>
        <input
          ref={inputRef}
          type="text"
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'ArrowUp' && history.length > 0) {
              e.preventDefault();
              const next = Math.min(histIdx + 1, history.length - 1);
              setHistIdx(next);
              setInput(history[next]);
            } else if (e.key === 'ArrowDown') {
              e.preventDefault();
              if (histIdx <= 0) {
                setHistIdx(-1);
                setInput('');
              } else {
                const next = histIdx - 1;
                setHistIdx(next);
                setInput(history[next]);
              }
            }
          }}
          aria-label="Terminal command input"
          placeholder="furryties-ctl status"
          className="flex-1 bg-transparent text-white placeholder:text-slate-500 focus:outline-none"
          autoFocus
        />
      </form>
    </div>
  );
};
