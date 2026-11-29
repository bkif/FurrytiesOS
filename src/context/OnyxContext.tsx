import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';
import {
  applyThemeToDocument,
  deriveThemeScheme,
  WALLPAPERS,
} from '../engine/themeEngine';
import {
  createInitialMetrics,
  INITIAL_PROCESSES,
  stepHardwareMetrics,
} from '../engine/telemetry';
import { INITIAL_VIRTUAL_FS } from '../data/virtualFs';
import { INITIAL_PACKAGES, INITIAL_SNAPSHOTS } from '../data/packages';
import type {
  AppId,
  BtrfsSnapshot,
  DesktopWindow,
  GlassMaterialProfile,
  GlassPreset,
  HardwareMetrics,
  LayoutMode,
  NotificationItem,
  OsdEvent,
  PackageEntry,
  PerformanceProfile,
  ProcessEntry,
  ResolvedTheme,
  SchemeVariant,
  VirtualFileNode,
  WallpaperOption,
} from '../types/onyx';

export interface AppCatalogEntry {
  appId: AppId;
  label: string;
  description: string;
  defaultTitle: string;
  shortcut: string;
}

export const APP_CATALOG: AppCatalogEntry[] = [
  {
    appId: 'onyx-term',
    label: 'Terminal',
    description: 'GPU-accelerated terminal emulator with onyx-ctl CLI',
    defaultTitle: 'onyx-term — zsh',
    shortcut: 'Super+Return',
  },
  {
    appId: 'onyx-files',
    label: 'Files',
    description: 'Native file manager with git status and preview pane',
    defaultTitle: 'onyx-files — /home/onyx',
    shortcut: 'Super+E',
  },
  {
    appId: 'onyx-code',
    label: 'Code',
    description: 'Liquid Glass code editor with Rope buffer & LSP diagnostics',
    defaultTitle: 'onyx-code — onyx-os',
    shortcut: 'Super+C',
  },
  {
    appId: 'onyx-monitor',
    label: 'Monitor',
    description: 'Real-time CPU, GPU, memory, and process telemetry',
    defaultTitle: 'onyx-monitor — System Telemetry',
    shortcut: 'Super+M',
  },
  {
    appId: 'onyx-pkg',
    label: 'Packages',
    description: 'Arch & AUR package manager with Btrfs rollback snapshots',
    defaultTitle: 'onyx-pkg — Arch / AUR Manager',
    shortcut: 'Super+P',
  },
  {
    appId: 'onyx-ai',
    label: 'Onyx AI',
    description: 'Local Ollama assistant with allowlisted onyx-ipc actions',
    defaultTitle: 'onyx-ai — Local Assistant',
    shortcut: 'Super+A',
  },
  {
    appId: 'onyx-settings',
    label: 'Settings',
    description: 'Live Matugen HCT & Liquid Glass shader tuner',
    defaultTitle: 'onyx-settings — System & Glass Tuner',
    shortcut: 'Super+,',
  },
];

interface OnyxContextValue {
  // Theme & Appearance
  theme: ResolvedTheme;
  wallpaper: WallpaperOption;
  wallpapers: WallpaperOption[];
  setWallpaperById: (id: string) => void;
  setSeedHex: (hex: string) => void;
  setDarkMode: (dark: boolean) => void;
  setSchemeVariant: (variant: SchemeVariant) => void;
  setGlassPreset: (preset: GlassPreset) => void;
  updateGlassOverride: (patch: Partial<GlassMaterialProfile>) => void;
  resetGlassOverrides: () => void;

  // Workspaces & Window Manager
  activeWorkspace: number;
  setActiveWorkspace: (ws: number) => void;
  layoutMode: LayoutMode;
  setLayoutMode: (mode: LayoutMode) => void;
  cycleLayoutMode: () => void;
  windows: DesktopWindow[];
  launchApp: (appId: AppId, customTitle?: string) => void;
  focusWindow: (id: number) => void;
  closeWindow: (id: number) => void;
  minimizeWindow: (id: number) => void;
  toggleFullscreenWindow: (id: number) => void;
  toggleFloatWindow: (id: number) => void;
  moveWindow: (id: number, x: number, y: number) => void;
  resizeWindow: (id: number, width: number, height: number) => void;
  moveWindowToWorkspace: (id: number, ws: number) => void;

  // Shell Overlays
  launcherOpen: boolean;
  toggleLauncher: () => void;
  closeLauncher: () => void;
  controlCenterOpen: boolean;
  toggleControlCenter: () => void;
  notificationsOpen: boolean;
  toggleNotifications: () => void;
  locked: boolean;
  lockSession: () => void;
  unlockSession: () => void;
  osd: OsdEvent | null;

  // Hardware & System State
  profile: PerformanceProfile;
  setProfile: (profile: PerformanceProfile) => void;
  metrics: HardwareMetrics;
  cpuHistory: number[];
  ramHistory: number[];
  gpuHistory: number[];
  volume: number;
  muted: boolean;
  setVolume: (v: number) => void;
  toggleMute: () => void;
  brightness: number;
  setBrightness: (v: number) => void;
  wifiEnabled: boolean;
  setWifiEnabled: (v: boolean) => void;
  wifiSsid: string;
  bluetoothEnabled: boolean;
  setBluetoothEnabled: (v: boolean) => void;
  dndEnabled: boolean;
  setDndEnabled: (v: boolean) => void;
  keymap: string;
  setKeymap: (km: string) => void;

  // Notifications
  notifications: NotificationItem[];
  toasts: NotificationItem[];
  pushNotification: (
    appName: string,
    title: string,
    body: string,
    urgency?: 'low' | 'normal' | 'critical'
  ) => void;
  dismissToast: (id: string) => void;
  clearNotifications: () => void;

  // Virtual Filesystem & Code Editor bridge
  files: VirtualFileNode[];
  activeCodeFile: string;
  setActiveCodeFile: (path: string) => void;
  openFileInCode: (path: string) => void;
  updateFileContent: (path: string, content: string) => void;
  createVirtualFile: (dirPath: string, name: string, content?: string) => boolean;

  // Processes & Packages
  processes: ProcessEntry[];
  signalProcess: (pid: number, signal: 'SIGTERM' | 'SIGKILL') => void;
  packages: PackageEntry[];
  snapshots: BtrfsSnapshot[];
  btrfsAutoSnapshot: boolean;
  setBtrfsAutoSnapshot: (v: boolean) => void;
  togglePackageInstall: (name: string) => void;
  upgradeAllPackages: () => number;
  rollbackSnapshot: (id: string) => void;
}

const OnyxContext = createContext<OnyxContextValue | null>(null);

export const OnyxProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [wallpaper, setWallpaper] = useState<WallpaperOption>(WALLPAPERS[0]);
  const [seedHex, setSeedHexState] = useState<string>(WALLPAPERS[0].seedHex);
  const [darkMode, setDarkModeState] = useState<boolean>(true);
  const [variant, setVariant] = useState<SchemeVariant>('tonal-spot');
  const [preset, setPreset] = useState<GlassPreset>('frosted-obsidian');
  const [glassOverride, setGlassOverride] = useState<Partial<GlassMaterialProfile>>({});

  const theme = useMemo(
    () => deriveThemeScheme(seedHex, darkMode, variant, preset, glassOverride),
    [seedHex, darkMode, variant, preset, glassOverride]
  );

  useEffect(() => {
    applyThemeToDocument(theme);
  }, [theme]);

  // Workspaces & windows
  const [activeWorkspace, setActiveWorkspace] = useState<number>(1);
  const [layoutMode, setLayoutModeState] = useState<LayoutMode>('bsp');
  const nextWindowId = useRef<number>(3);
  const topZ = useRef<number>(20);

  const [windows, setWindows] = useState<DesktopWindow[]>([
    {
      id: 1,
      appId: 'onyx-term',
      title: 'onyx-term — zsh',
      workspaceId: 1,
      focused: true,
      minimized: false,
      fullscreen: false,
      floating: false,
      x: 80,
      y: 72,
      width: 680,
      height: 480,
      zIndex: 11,
    },
    {
      id: 2,
      appId: 'onyx-monitor',
      title: 'onyx-monitor — System Telemetry',
      workspaceId: 1,
      focused: false,
      minimized: false,
      fullscreen: false,
      floating: false,
      x: 420,
      y: 112,
      width: 720,
      height: 500,
      zIndex: 10,
    },
  ]);

  // Overlays
  const [launcherOpen, setLauncherOpen] = useState(false);
  const [controlCenterOpen, setControlCenterOpen] = useState(false);
  const [notificationsOpen, setNotificationsOpen] = useState(false);
  const [locked, setLocked] = useState(false);
  const [osd, setOsd] = useState<OsdEvent | null>(null);
  const osdTimer = useRef<number | null>(null);

  const triggerOsd = useCallback(
    (kind: OsdEvent['kind'], label: string, value?: number, detail?: string) => {
      if (osdTimer.current) window.clearTimeout(osdTimer.current);
      setOsd({ id: Date.now(), kind, label, value, detail });
      osdTimer.current = window.setTimeout(() => setOsd(null), 1800);
    },
    []
  );

  // Hardware & system state
  const [profile, setProfileState] = useState<PerformanceProfile>('dev-ai');
  const [metrics, setMetrics] = useState<HardwareMetrics>(() => createInitialMetrics('dev-ai'));
  const [cpuHistory, setCpuHistory] = useState<number[]>(() =>
    Array.from({ length: 40 }, (_, i) => 20 + Math.sin(i * 0.4) * 6 + (i % 4))
  );
  const [ramHistory, setRamHistory] = useState<number[]>(() =>
    Array.from({ length: 40 }, () => 29.4)
  );
  const [gpuHistory, setGpuHistory] = useState<number[]>(() =>
    Array.from({ length: 40 }, (_, i) => 34 + Math.cos(i * 0.3) * 7)
  );

  const [volume, setVolumeState] = useState(0.68);
  const [muted, setMuted] = useState(false);
  const [brightness, setBrightnessState] = useState(0.84);
  const [wifiEnabled, setWifiEnabled] = useState(true);
  const [wifiSsid] = useState('Onyx-Lab-6GHz');
  const [bluetoothEnabled, setBluetoothEnabled] = useState(true);
  const [dndEnabled, setDndEnabled] = useState(false);
  const [keymap, setKeymapState] = useState('ch (fr)');

  // Notifications
  const [notifications, setNotifications] = useState<NotificationItem[]>([
    {
      id: 'welcome-1',
      appName: 'onyxd',
      title: 'Onyx OS Session Ready',
      body: 'Liquid Glass compositor active. Press Alt+Space for launcher or try onyx-ctl in Terminal.',
      urgency: 'normal',
      createdAt: Date.now() - 45_000,
      read: false,
    },
    {
      id: 'pkg-1',
      appName: 'onyx-pkg',
      title: '4 Package Updates Available',
      body: 'onyx-compositor, onyx-shell, linux-zen, and ollama have updates ready with Btrfs snapshots.',
      urgency: 'low',
      createdAt: Date.now() - 180_000,
      read: true,
    },
  ]);
  const [toasts, setToasts] = useState<NotificationItem[]>([]);

  const pushNotification = useCallback(
    (
      appName: string,
      title: string,
      body: string,
      urgency: 'low' | 'normal' | 'critical' = 'normal'
    ) => {
      const item: NotificationItem = {
        id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
        appName,
        title,
        body,
        urgency,
        createdAt: Date.now(),
        read: false,
      };
      setNotifications((prev) => [item, ...prev].slice(0, 25));
      if (!dndEnabled || urgency === 'critical') {
        setToasts((prev) => [item, ...prev].slice(0, 3));
        window.setTimeout(() => {
          setToasts((prev) => prev.filter((t) => t.id !== item.id));
        }, 4800);
      }
    },
    [dndEnabled]
  );

  const dismissToast = useCallback((id: string) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const clearNotifications = useCallback(() => {
    setNotifications([]);
    setToasts([]);
  }, []);

  // Telemetry tick
  useEffect(() => {
    const timer = window.setInterval(() => {
      setMetrics((prev) => {
        const next = stepHardwareMetrics(prev, profile);
        setCpuHistory((h) => [...h.slice(1), next.cpuTotalPercent]);
        setRamHistory((h) => [
          ...h.slice(1),
          Number(((next.ramUsedGiB / next.ramTotalGiB) * 100).toFixed(1)),
        ]);
        setGpuHistory((h) => [...h.slice(1), next.gpuUtilPercent]);
        return next;
      });
    }, 1000);
    return () => window.clearInterval(timer);
  }, [profile]);

  // Theme setters
  const setWallpaperById = useCallback(
    (id: string) => {
      const found = WALLPAPERS.find((w) => w.id === id);
      if (!found) return;
      setWallpaper(found);
      setSeedHexState(found.seedHex);
      setDarkModeState(found.preferredDark);
      setPreset(found.preferredDark ? 'frosted-obsidian' : 'crystal-daylight');
      setGlassOverride({});
      pushNotification(
        'onyx-theme',
        `Wallpaper: ${found.name}`,
        `Extracted HCT seed ${found.seedHex} and updated Liquid Glass uniforms.`
      );
    },
    [pushNotification]
  );

  const setSeedHex = useCallback((hex: string) => {
    if (/^#[0-9a-fA-F]{6}$/.test(hex.trim())) {
      setSeedHexState(hex.trim().toUpperCase());
    }
  }, []);

  const setDarkMode = useCallback((dark: boolean) => {
    setDarkModeState(dark);
  }, []);

  const setGlassPreset = useCallback((p: GlassPreset) => {
    setPreset(p);
    setGlassOverride({});
  }, []);

  const updateGlassOverride = useCallback((patch: Partial<GlassMaterialProfile>) => {
    setGlassOverride((prev) => ({ ...prev, ...patch }));
  }, []);

  const resetGlassOverrides = useCallback(() => {
    setGlassOverride({});
  }, []);

  // System controls
  const setProfile = useCallback(
    (p: PerformanceProfile) => {
      setProfileState(p);
      const labelMap: Record<PerformanceProfile, string> = {
        gaming: 'Gaming (Performance)',
        'dev-ai': 'Dev / AI (Schedutil)',
        silent: 'Silent (Powersave)',
      };
      triggerOsd('profile', 'Performance Profile', undefined, labelMap[p]);
      if (p === 'gaming') {
        setPreset('gaming-hud');
      }
    },
    [triggerOsd]
  );

  const setVolume = useCallback(
    (v: number) => {
      const clamped = Math.max(0, Math.min(1, v));
      setVolumeState(clamped);
      if (clamped > 0 && muted) setMuted(false);
      triggerOsd('volume', 'PipeWire Volume', Math.round(clamped * 100));
    },
    [muted, triggerOsd]
  );

  const toggleMute = useCallback(() => {
    setMuted((prev) => {
      const next = !prev;
      triggerOsd('volume', next ? 'Audio Muted' : 'Audio Unmuted', next ? 0 : Math.round(volume * 100));
      return next;
    });
  }, [triggerOsd, volume]);

  const setBrightness = useCallback(
    (v: number) => {
      const clamped = Math.max(0.25, Math.min(1, v));
      setBrightnessState(clamped);
      triggerOsd('brightness', 'Display Brightness', Math.round(clamped * 100));
    },
    [triggerOsd]
  );

  const setKeymap = useCallback(
    (km: string) => {
      setKeymapState(km);
      triggerOsd('keymap', 'XKB Keymap', undefined, km);
    },
    [triggerOsd]
  );

  // Window manager operations
  const focusWindow = useCallback((id: number) => {
    topZ.current += 1;
    const z = topZ.current;
    setWindows((prev) =>
      prev.map((w) =>
        w.id === id
          ? { ...w, focused: true, minimized: false, zIndex: z }
          : { ...w, focused: false }
      )
    );
  }, []);

  const launchApp = useCallback(
    (appId: AppId, customTitle?: string) => {
      setLauncherOpen(false);
      setControlCenterOpen(false);
      setNotificationsOpen(false);

      setWindows((prev) => {
        const existing = prev.find((w) => w.appId === appId);
        if (existing) {
          topZ.current += 1;
          const z = topZ.current;
          setActiveWorkspace(existing.workspaceId);
          return prev.map((w) =>
            w.id === existing.id
              ? { ...w, focused: true, minimized: false, zIndex: z }
              : { ...w, focused: false }
          );
        }

        const spec = APP_CATALOG.find((a) => a.appId === appId);
        const id = nextWindowId.current++;
        topZ.current += 1;
        const offset = (id % 5) * 32;
        const newWin: DesktopWindow = {
          id,
          appId,
          title: customTitle ?? spec?.defaultTitle ?? appId,
          workspaceId: activeWorkspace,
          focused: true,
          minimized: false,
          fullscreen: false,
          floating: layoutMode === 'floating',
          x: 110 + offset,
          y: 72 + offset,
          width: 780,
          height: 520,
          zIndex: topZ.current,
        };
        return [...prev.map((w) => ({ ...w, focused: false })), newWin];
      });
    },
    [activeWorkspace, layoutMode]
  );

  const closeWindow = useCallback((id: number) => {
    setWindows((prev) => {
      const remaining = prev.filter((w) => w.id !== id);
      if (remaining.length > 0 && !remaining.some((w) => w.focused)) {
        const last = remaining[remaining.length - 1];
        return remaining.map((w) =>
          w.id === last.id ? { ...w, focused: true } : w
        );
      }
      return remaining;
    });
  }, []);

  const minimizeWindow = useCallback((id: number) => {
    setWindows((prev) =>
      prev.map((w) =>
        w.id === id ? { ...w, minimized: true, focused: false } : w
      )
    );
  }, []);

  const toggleFullscreenWindow = useCallback((id: number) => {
    setWindows((prev) =>
      prev.map((w) =>
        w.id === id ? { ...w, fullscreen: !w.fullscreen, focused: true } : w
      )
    );
  }, []);

  const toggleFloatWindow = useCallback((id: number) => {
    setWindows((prev) =>
      prev.map((w) =>
        w.id === id ? { ...w, floating: !w.floating, focused: true } : w
      )
    );
  }, []);

  const moveWindow = useCallback((id: number, x: number, y: number) => {
    setWindows((prev) =>
      prev.map((w) => (w.id === id ? { ...w, x, y } : w))
    );
  }, []);

  const resizeWindow = useCallback((id: number, width: number, height: number) => {
    setWindows((prev) =>
      prev.map((w) =>
        w.id === id
          ? { ...w, width: Math.max(420, width), height: Math.max(300, height) }
          : w
      )
    );
  }, []);

  const moveWindowToWorkspace = useCallback((id: number, ws: number) => {
    setWindows((prev) =>
      prev.map((w) => (w.id === id ? { ...w, workspaceId: ws } : w))
    );
  }, []);

  const setLayoutMode = useCallback(
    (mode: LayoutMode) => {
      setLayoutModeState(mode);
      setWindows((prev) =>
        prev.map((w) =>
          w.workspaceId === activeWorkspace
            ? { ...w, floating: mode === 'floating' }
            : w
        )
      );
      const label =
        mode === 'bsp'
          ? 'BSP Tiling'
          : mode === 'master-stack'
          ? 'Master-Stack'
          : 'Floating';
      triggerOsd('layout', 'Compositor Layout', undefined, label);
    },
    [activeWorkspace, triggerOsd]
  );

  const cycleLayoutMode = useCallback(() => {
    const order: LayoutMode[] = ['bsp', 'master-stack', 'floating'];
    const next = order[(order.indexOf(layoutMode) + 1) % order.length];
    setLayoutMode(next);
  }, [layoutMode, setLayoutMode]);

  // Overlay mutual exclusivity (matching onyx-shell/src/shell_state.rs)
  const toggleLauncher = useCallback(() => {
    setLauncherOpen((prev) => {
      if (!prev) {
        setControlCenterOpen(false);
        setNotificationsOpen(false);
      }
      return !prev;
    });
  }, []);

  const closeLauncher = useCallback(() => setLauncherOpen(false), []);

  const toggleControlCenter = useCallback(() => {
    setControlCenterOpen((prev) => {
      if (!prev) {
        setLauncherOpen(false);
        setNotificationsOpen(false);
      }
      return !prev;
    });
  }, []);

  const toggleNotifications = useCallback(() => {
    setNotificationsOpen((prev) => {
      if (!prev) {
        setLauncherOpen(false);
        setControlCenterOpen(false);
        setNotifications((list) => list.map((n) => ({ ...n, read: true })));
      }
      return !prev;
    });
  }, []);

  const lockSession = useCallback(() => {
    setLauncherOpen(false);
    setControlCenterOpen(false);
    setNotificationsOpen(false);
    setLocked(true);
  }, []);

  const unlockSession = useCallback(() => {
    setLocked(false);
  }, []);

  // Keyboard shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setLauncherOpen(false);
        setControlCenterOpen(false);
        setNotificationsOpen(false);
        return;
      }
      if ((e.altKey && e.code === 'Space') || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k')) {
        e.preventDefault();
        if (!locked) toggleLauncher();
        return;
      }
      if (e.altKey && e.key.toLowerCase() === 'l') {
        e.preventDefault();
        lockSession();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [locked, lockSession, toggleLauncher]);

  // Virtual FS & Code Editor state
  const [files, setFiles] = useState<VirtualFileNode[]>(INITIAL_VIRTUAL_FS);
  const [activeCodeFile, setActiveCodeFile] = useState<string>(
    '/home/onyx/Projects/onyx-os/shell_state.rs'
  );

  const openFileInCode = useCallback(
    (path: string) => {
      setActiveCodeFile(path);
      launchApp('onyx-code');
    },
    [launchApp]
  );

  const updateFileContent = useCallback((path: string, content: string) => {
    setFiles((prev) =>
      prev.map((f) =>
        f.path === path
          ? {
              ...f,
              content,
              sizeBytes: new Blob([content]).size,
              modified: new Date().toISOString().slice(0, 16).replace('T', ' '),
              gitStatus: 'M',
            }
          : f
      )
    );
  }, []);

  const createVirtualFile = useCallback(
    (dirPath: string, name: string, content = ''): boolean => {
      const cleanName = name.trim().replace(/\//g, '');
      if (!cleanName) return false;
      const fullPath = `${dirPath.replace(/\/$/, '')}/${cleanName}`;
      let created = false;
      setFiles((prev) => {
        if (prev.some((f) => f.path === fullPath)) return prev;
        created = true;
        const ext = cleanName.split('.').pop()?.toLowerCase();
        const lang =
          ext === 'rs'
            ? 'rust'
            : ext === 'json'
            ? 'json'
            : ext === 'toml'
            ? 'toml'
            : ext === 'md'
            ? 'markdown'
            : 'text';
        return [
          ...prev,
          {
            path: fullPath,
            name: cleanName,
            kind: 'file',
            sizeBytes: content.length,
            modified: new Date().toISOString().slice(0, 16).replace('T', ' '),
            permissions: '-rw-r--r--',
            gitStatus: 'A',
            language: lang,
            content,
          },
        ];
      });
      return created;
    },
    []
  );

  // Processes
  const [processes, setProcesses] = useState<ProcessEntry[]>(INITIAL_PROCESSES);

  const signalProcess = useCallback(
    (pid: number, signal: 'SIGTERM' | 'SIGKILL') => {
      const target = processes.find((p) => p.pid === pid);
      if (!target) return;
      if (['onyxd', 'onyx-compositor', 'onyx-shell'].includes(target.name)) {
        pushNotification(
          'onyx-monitor',
          `Protected System Process`,
          `Cannot send ${signal} to core daemon '${target.name}' (PID ${pid}).`,
          'critical'
        );
        return;
      }
      setProcesses((prev) => prev.filter((p) => p.pid !== pid));
      pushNotification(
        'onyx-monitor',
        `Sent ${signal} to ${target.name}`,
        `Process PID ${pid} terminated cleanly.`
      );
    },
    [processes, pushNotification]
  );

  // Packages & Btrfs snapshots
  const [packages, setPackages] = useState<PackageEntry[]>(INITIAL_PACKAGES);
  const [snapshots, setSnapshots] = useState<BtrfsSnapshot[]>(INITIAL_SNAPSHOTS);
  const [btrfsAutoSnapshot, setBtrfsAutoSnapshot] = useState(true);

  const togglePackageInstall = useCallback(
    (name: string) => {
      const pkg = packages.find((p) => p.name === name);
      if (!pkg) return;
      const installing = !pkg.installed;
      if (btrfsAutoSnapshot) {
        const now = new Date();
        const stamp = now.toISOString().slice(0, 16).replace('T', ' ');
        setSnapshots((prev) => [
          {
            id: `snap-${Date.now()}`,
            label: `@snapshots/pre-${installing ? 'install' : 'remove'}-${name}`,
            timestamp: stamp,
            trigger: `onyx-pkg ${installing ? 'install' : 'remove'} ${name}`,
            sizeMiB: Math.round(140 + pkg.sizeMiB),
          },
          ...prev,
        ]);
      }
      setPackages((prev) =>
        prev.map((p) =>
          p.name === name ? { ...p, installed: installing, newVersion: undefined } : p
        )
      );
      pushNotification(
        'onyx-pkg',
        `${installing ? 'Installed' : 'Removed'} ${name}`,
        btrfsAutoSnapshot
          ? `Transaction complete with pre-change Btrfs snapshot.`
          : `Transaction complete (${pkg.sizeMiB.toFixed(1)} MiB).`
      );
    },
    [btrfsAutoSnapshot, packages, pushNotification]
  );

  const upgradeAllPackages = useCallback((): number => {
    const updatable = packages.filter((p) => p.installed && p.newVersion);
    if (updatable.length === 0) return 0;
    if (btrfsAutoSnapshot) {
      const stamp = new Date().toISOString().slice(0, 16).replace('T', ' ');
      setSnapshots((prev) => [
        {
          id: `snap-${Date.now()}`,
          label: `@snapshots/pre-sysupgrade-${updatable.length}pkgs`,
          timestamp: stamp,
          trigger: `onyx-pkg upgrade (${updatable.map((u) => u.name).join(', ')})`,
          sizeMiB: 348,
        },
        ...prev,
      ]);
    }
    setPackages((prev) =>
      prev.map((p) =>
        p.installed && p.newVersion
          ? { ...p, version: p.newVersion, newVersion: undefined }
          : p
      )
    );
    pushNotification(
      'onyx-pkg',
      `Upgraded ${updatable.length} Packages`,
      `System is now up to date. Btrfs rollback snapshot recorded.`
    );
    return updatable.length;
  }, [btrfsAutoSnapshot, packages, pushNotification]);

  const rollbackSnapshot = useCallback(
    (id: string) => {
      const snap = snapshots.find((s) => s.id === id);
      if (!snap) return;
      pushNotification(
        'onyx-pkg',
        `Btrfs Rollback Queued`,
        `Subvolume ${snap.label} marked active for next systemd-boot entry.`
      );
    },
    [pushNotification, snapshots]
  );

  const value: OnyxContextValue = {
    theme,
    wallpaper,
    wallpapers: WALLPAPERS,
    setWallpaperById,
    setSeedHex,
    setDarkMode,
    setSchemeVariant: setVariant,
    setGlassPreset,
    updateGlassOverride,
    resetGlassOverrides,
    activeWorkspace,
    setActiveWorkspace,
    layoutMode,
    setLayoutMode,
    cycleLayoutMode,
    windows,
    launchApp,
    focusWindow,
    closeWindow,
    minimizeWindow,
    toggleFullscreenWindow,
    toggleFloatWindow,
    moveWindow,
    resizeWindow,
    moveWindowToWorkspace,
    launcherOpen,
    toggleLauncher,
    closeLauncher,
    controlCenterOpen,
    toggleControlCenter,
    notificationsOpen,
    toggleNotifications,
    locked,
    lockSession,
    unlockSession,
    osd,
    profile,
    setProfile,
    metrics,
    cpuHistory,
    ramHistory,
    gpuHistory,
    volume,
    muted,
    setVolume,
    toggleMute,
    brightness,
    setBrightness,
    wifiEnabled,
    setWifiEnabled,
    wifiSsid,
    bluetoothEnabled,
    setBluetoothEnabled,
    dndEnabled,
    setDndEnabled,
    keymap,
    setKeymap,
    notifications,
    toasts,
    pushNotification,
    dismissToast,
    clearNotifications,
    files,
    activeCodeFile,
    setActiveCodeFile,
    openFileInCode,
    updateFileContent,
    createVirtualFile,
    processes,
    signalProcess,
    packages,
    snapshots,
    btrfsAutoSnapshot,
    setBtrfsAutoSnapshot,
    togglePackageInstall,
    upgradeAllPackages,
    rollbackSnapshot,
  };

  return <OnyxContext.Provider value={value}>{children}</OnyxContext.Provider>;
};

export function useOnyx(): OnyxContextValue {
  const ctx = useContext(OnyxContext);
  if (!ctx) {
    throw new Error('useOnyx must be used inside OnyxProvider');
  }
  return ctx;
}
