import React, { useEffect, useState } from 'react';
import {
  Activity,
  FolderOpen,
  Lock,
  Search,
  Settings,
  Terminal,
  Unlock,
  X,
} from 'lucide-react';
import type {
  AppId,
  GraphicsBackendMode,
  MatugenPalette,
  PerformanceProfile,
  WallpaperItem,
} from '../types/os';

interface ControlCenterProps {
  open: boolean;
  onClose: () => void;
  profile: PerformanceProfile;
  graphicsMode: GraphicsBackendMode;
  palette: MatugenPalette;
  activeWallpaper: WallpaperItem;
  onSetProfile: (profile: PerformanceProfile) => void;
  onSetGraphicsMode: (mode: GraphicsBackendMode) => void;
  onOpenSettings: () => void;
}

export const ControlCenter: React.FC<ControlCenterProps> = ({
  open,
  onClose,
  profile,
  graphicsMode,
  palette,
  activeWallpaper,
  onSetProfile,
  onSetGraphicsMode,
  onOpenSettings,
}) => {
  if (!open) return null;

  return (
    <div className="fixed top-16 right-4 z-50 w-80 liquid-glass-strong rounded-2xl p-5 space-y-5">
      <div className="flex items-center justify-between">
        <div>
          <div className="text-sm font-semibold text-white">Control Center</div>
          <div className="text-xs text-slate-400">furrytiesd · /run/furrytiesd.sock</div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="Close Control Center"
          className="h-7 w-7 rounded-md flex items-center justify-center text-slate-400 hover:text-white hover:bg-white/10"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      <div className="space-y-2">
        <div className="text-xs font-medium text-slate-300">Power Profile</div>
        <div className="grid grid-cols-3 gap-1.5 p-1 rounded-lg bg-white/8">
          {(
            [
              { id: 'gaming', label: 'Gaming' },
              { id: 'dev-ai', label: 'Dev-AI' },
              { id: 'silent', label: 'Silent' },
            ] as const
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => onSetProfile(item.id)}
              className={`py-1.5 rounded-md text-xs font-medium transition-colors ${
                profile === item.id ? 'text-slate-950 font-semibold' : 'text-slate-300 hover:text-white'
              }`}
              style={profile === item.id ? { backgroundColor: palette.primary } : undefined}
            >
              {item.label}
            </button>
          ))}
        </div>
      </div>

      <div className="space-y-2">
        <div className="text-xs font-medium text-slate-300">Graphics Backend</div>
        <div className="grid grid-cols-2 gap-1.5 p-1 rounded-lg bg-white/8">
          {(
            [
              { id: 'hardware-drm', label: 'DRM/KMS' },
              { id: 'vm-llvmpipe', label: 'VM llvmpipe' },
            ] as const
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => onSetGraphicsMode(item.id)}
              className={`py-1.5 rounded-md text-xs font-medium transition-colors ${
                graphicsMode === item.id
                  ? 'text-slate-950 font-semibold'
                  : 'text-slate-300 hover:text-white'
              }`}
              style={graphicsMode === item.id ? { backgroundColor: palette.primary } : undefined}
            >
              {item.label}
            </button>
          ))}
        </div>
      </div>

      <div className="pt-3 border-t border-white/10 flex items-center justify-between gap-3">
        <div className="min-w-0">
          <div className="text-xs font-medium text-white truncate">{activeWallpaper.title}</div>
          <div className="font-mono text-[11px] text-slate-400">
            Matugen {palette.seedHex}
          </div>
        </div>
        <button
          type="button"
          onClick={() => {
            onClose();
            onOpenSettings();
          }}
          className="px-3 py-1.5 rounded-lg text-xs font-medium bg-white/12 text-white hover:bg-white/20 transition-colors whitespace-nowrap shrink-0"
        >
          Appearance
        </button>
      </div>
    </div>
  );
};

interface LauncherModalProps {
  open: boolean;
  onClose: () => void;
  palette: MatugenPalette;
  onLaunch: (id: AppId) => void;
}

const LAUNCHER_ITEMS: Array<{
  id: AppId;
  title: string;
  binary: string;
  desc: string;
  icon: React.ComponentType<{ className?: string }>;
}> = [
  {
    id: 'settings',
    title: 'System Settings',
    binary: 'furryties-settings',
    desc: 'Wallpapers, Matugen HCT palette, Liquid Glass shaders & VM boot readiness',
    icon: Settings,
  },
  {
    id: 'terminal',
    title: 'Terminal',
    binary: 'furryties-term',
    desc: 'Interactive shell with furryties-ctl IPC commands',
    icon: Terminal,
  },
  {
    id: 'monitor',
    title: 'System Monitor',
    binary: 'furryties-monitor',
    desc: 'Real-time CPU, RAM, GPU sparklines & process inspector',
    icon: Activity,
  },
  {
    id: 'files',
    title: 'File Manager',
    binary: 'furryties-files',
    desc: 'Browse bundled furry wallpapers, ArchISO boot files & 15 Rust crates',
    icon: FolderOpen,
  },
];

export const LauncherModal: React.FC<LauncherModalProps> = ({
  open,
  onClose,
  palette,
  onLaunch,
}) => {
  const [query, setQuery] = useState('');

  if (!open) return null;

  const q = query.trim().toLowerCase();
  const items = LAUNCHER_ITEMS.filter(
    (item) =>
      !q ||
      item.title.toLowerCase().includes(q) ||
      item.binary.toLowerCase().includes(q) ||
      item.desc.toLowerCase().includes(q)
  );

  return (
    <div
      className="fixed inset-0 z-50 bg-black/45 backdrop-blur-sm flex items-start justify-center pt-24 px-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div className="w-full max-w-lg liquid-glass-strong rounded-2xl overflow-hidden">
        <div className="px-4 py-3.5 border-b border-white/10 flex items-center gap-3">
          <Search className="w-4 h-4 text-slate-400 shrink-0" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Launch FurrytiesOS applications..."
            className="flex-1 bg-transparent text-sm text-white placeholder:text-slate-400 focus:outline-none"
            autoFocus
          />
          <button
            type="button"
            onClick={onClose}
            className="text-xs text-slate-400 hover:text-white px-2 py-1 rounded bg-white/8"
          >
            Esc
          </button>
        </div>
        <div className="p-2 space-y-1">
          {items.map(({ id, title, binary, desc, icon: Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                onLaunch(id);
                setQuery('');
                onClose();
              }}
              className="w-full text-left px-3 py-3 rounded-xl hover:bg-white/10 transition-colors flex items-center gap-3.5"
            >
              <div
                className="h-9 w-9 rounded-lg flex items-center justify-center shrink-0"
                style={{ backgroundColor: palette.primarySoft, color: palette.primary }}
              >
                <Icon className="w-4 h-4" />
              </div>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-medium text-white">{title}</span>
                  <span className="font-mono text-[11px] text-slate-400">{binary}</span>
                </div>
                <div className="text-xs text-slate-400 truncate">{desc}</div>
              </div>
            </button>
          ))}
          {items.length === 0 && (
            <div className="py-8 text-center text-xs text-slate-400">
              No matching FurrytiesOS applications.
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

interface LockScreenProps {
  locked: boolean;
  wallpaper: WallpaperItem;
  palette: MatugenPalette;
  onUnlock: () => void;
}

export const LockScreen: React.FC<LockScreenProps> = ({
  locked,
  wallpaper,
  palette,
  onUnlock,
}) => {
  const [now, setNow] = useState(() => new Date());
  const [imgFailed, setImgFailed] = useState(false);

  useEffect(() => {
    setImgFailed(false);
  }, [wallpaper.id]);

  useEffect(() => {
    if (!locked) return;
    const id = window.setInterval(() => setNow(new Date()), 1000);
    return () => window.clearInterval(id);
  }, [locked]);

  if (!locked) return null;

  return (
    <div className="fixed inset-0 z-50 flex flex-col items-center justify-center p-6 bg-slate-950">
      {!imgFailed && (
        <img
          src={wallpaper.posterUrl ?? wallpaper.assetUrl}
          alt={wallpaper.title}
          referrerPolicy="no-referrer"
          onError={() => setImgFailed(true)}
          className="absolute inset-0 w-full h-full object-cover scale-105 blur-md"
        />
      )}
      <div className="absolute inset-0 bg-slate-950/60" />

      <div className="relative z-10 liquid-glass-strong rounded-2xl p-8 w-full max-w-sm text-center space-y-6">
        <div className="space-y-1">
          <div className="font-mono text-4xl font-semibold text-white tabular-nums">
            {now.toLocaleTimeString('fr-CH', { hour: '2-digit', minute: '2-digit' })}
          </div>
          <div className="text-xs text-slate-300 capitalize">
            {now.toLocaleDateString('fr-CH', {
              weekday: 'long',
              day: 'numeric',
              month: 'long',
            })}
          </div>
        </div>

        <div className="space-y-1 pt-2 border-t border-white/10">
          <div className="flex items-center justify-center gap-2 text-sm font-medium text-white">
            <Lock className="w-4 h-4" style={{ color: palette.primary }} />
            <span>furryties</span>
          </div>
          <div className="text-xs text-slate-400">FurrytiesOS Live Session · Passwordless Unlock</div>
        </div>

        <button
          type="button"
          onClick={onUnlock}
          className="w-full py-2.5 px-4 rounded-xl text-xs font-semibold text-slate-950 flex items-center justify-center gap-2 transition-opacity hover:opacity-90"
          style={{ backgroundColor: palette.primary }}
        >
          <Unlock className="w-3.5 h-3.5" />
          <span>Unlock Desktop</span>
        </button>
      </div>
    </div>
  );
};

interface BootOverlayProps {
  open: boolean;
  graphicsMode: GraphicsBackendMode;
  onClose: () => void;
}

const BOOT_STEPS = [
  'UEFI systemd-boot: Loading FurrytiesOS (x86_64, UEFI)',
  '[  OK  ] Pre-populated /etc/hostname (furryties), locale fr_CH.UTF-8, keymap fr_CH',
  '[  OK  ] Generated /etc/machine-id silently (systemd-firstboot bypassed)',
  '[  OK  ] Started FurrytiesOS System Telemetry & IPC Daemon (furrytiesd.service)',
  '[  OK  ] Getty tty1 passwordless autologin authenticated user "furryties"',
  '[  OK  ] Verified graphics backend & VM llvmpipe software-GL fallback guard',
  '[  OK  ] Started furryties-compositor + furryties-shell with furryties-03.mp4 live video & Matugen HCT',
];

export const BootOverlay: React.FC<BootOverlayProps> = ({ open, graphicsMode, onClose }) => {
  const [visibleCount, setVisibleCount] = useState(0);

  useEffect(() => {
    if (!open) return;
    setVisibleCount(1);
    const id = window.setInterval(() => {
      setVisibleCount((prev) => {
        if (prev >= BOOT_STEPS.length) {
          window.clearInterval(id);
          return prev;
        }
        return prev + 1;
      });
    }, 260);
    return () => window.clearInterval(id);
  }, [open]);

  if (!open) return null;

  return (
    <div className="fixed inset-0 z-50 bg-slate-950/95 backdrop-blur-md flex items-center justify-center p-6">
      <div className="w-full max-w-2xl rounded-2xl border border-white/15 bg-slate-950 p-6 space-y-5">
        <div className="flex items-center justify-between border-b border-white/10 pb-3">
          <div>
            <div className="text-sm font-semibold text-white">FurrytiesOS Live ISO Boot Sequence</div>
            <div className="text-xs text-slate-400">
              Mode: {graphicsMode === 'vm-llvmpipe' ? 'VirtualBox / QEMU llvmpipe SW-GL' : 'UEFI Hardware DRM/KMS'}
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="px-3 py-1.5 rounded-lg text-xs font-medium bg-white/10 text-white hover:bg-white/20 transition-colors"
          >
            Return to Desktop
          </button>
        </div>

        <div className="font-mono text-xs space-y-2 min-h-48">
          {BOOT_STEPS.slice(0, visibleCount).map((line, idx) => (
            <div
              key={idx}
              className={line.startsWith('[  OK  ]') ? 'text-emerald-400' : 'text-slate-200'}
            >
              {line}
            </div>
          ))}
        </div>

        <div className="flex items-center justify-between pt-2 border-t border-white/10 text-xs text-slate-400">
          <span>Non-interactive boot verified · Zero login halts</span>
          {visibleCount >= BOOT_STEPS.length && (
            <button
              type="button"
              onClick={onClose}
              className="px-3.5 py-2 rounded-lg text-xs font-semibold bg-white text-slate-950 hover:bg-slate-200 transition-colors"
            >
              Enter FurrytiesOS Desktop
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
