import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { BUNDLED_WALLPAPERS } from './data/furrytiesData';
import { buildMatugenPalette, extractSeedFromImageUrl } from './engine/matugen';
import { TopBar } from './components/TopBar';
import { Dock } from './components/Dock';
import { DesktopWindow } from './components/DesktopWindow';
import { SettingsApp } from './components/SettingsApp';
import { TerminalApp } from './components/TerminalApp';
import { MonitorApp } from './components/MonitorApp';
import { FilesApp } from './components/FilesApp';
import { LiveWallpaperCanvas } from './components/LiveWallpaperCanvas';
import {
  BootOverlay,
  ControlCenter,
  LauncherModal,
  LockScreen,
} from './components/Overlays';
import type {
  AppId,
  GlassUniforms,
  GraphicsBackendMode,
  OsNotification,
  PerformanceProfile,
  WallpaperItem,
  WindowState,
} from './types/os';

const INITIAL_WINDOWS: Record<AppId, WindowState> = {
  settings: {
    id: 'settings',
    title: 'System Settings',
    binary: 'furryties-settings',
    isOpen: true,
    isMinimized: false,
    isMaximized: false,
    workspace: 1,
    zIndex: 20,
    x: 96,
    y: 78,
    width: 920,
    height: 600,
  },
  terminal: {
    id: 'terminal',
    title: 'Terminal',
    binary: 'furryties-term',
    isOpen: false,
    isMinimized: false,
    isMaximized: false,
    workspace: 1,
    zIndex: 19,
    x: 168,
    y: 112,
    width: 760,
    height: 480,
  },
  monitor: {
    id: 'monitor',
    title: 'System Monitor',
    binary: 'furryties-monitor',
    isOpen: false,
    isMinimized: false,
    isMaximized: false,
    workspace: 1,
    zIndex: 18,
    x: 132,
    y: 96,
    width: 840,
    height: 560,
  },
  files: {
    id: 'files',
    title: 'File Manager',
    binary: 'furryties-files',
    isOpen: false,
    isMinimized: false,
    isMaximized: false,
    workspace: 1,
    zIndex: 17,
    x: 116,
    y: 88,
    width: 900,
    height: 560,
  },
};

export function App() {
  const [activeWallpaper, setActiveWallpaper] = useState<WallpaperItem>(BUNDLED_WALLPAPERS[0]);
  const [seedHex, setSeedHex] = useState<string>(BUNDLED_WALLPAPERS[0].fallbackSeed);
  const [uniforms, setUniforms] = useState<GlassUniforms>({
    blurPx: 24,
    opacity: 0.72,
    cornerRadiusPx: 14,
    autoExtractMatugen: true,
  });

  const [profile, setProfile] = useState<PerformanceProfile>('dev-ai');
  const [graphicsMode, setGraphicsMode] = useState<GraphicsBackendMode>('hardware-drm');
  const [activeWorkspace, setActiveWorkspace] = useState<number>(1);
  const [windows, setWindows] = useState<Record<AppId, WindowState>>(INITIAL_WINDOWS);
  const [focusedApp, setFocusedApp] = useState<AppId | null>('settings');
  const [controlCenterOpen, setControlCenterOpen] = useState(false);
  const [launcherOpen, setLauncherOpen] = useState(false);
  const [locked, setLocked] = useState(false);
  const [bootOverlayOpen, setBootOverlayOpen] = useState(false);
  const [notifications, setNotifications] = useState<OsNotification[]>([]);
  const [wallpaperFailed, setWallpaperFailed] = useState(false);
  const [videoFailed, setVideoFailed] = useState(false);
  const [videoPaused, setVideoPaused] = useState(false);

  const zCounter = useRef(25);
  const videoRef = useRef<HTMLVideoElement | null>(null);

  // Only full-bleed lockscreen truly occludes the preview viewport; maximized Liquid Glass
  // windows remain translucent with top-bar/dock margins so the live wallpaper stays animated.
  const isOccluded = locked;

  const effectiveVideoPaused = videoPaused || isOccluded;

  const palette = useMemo(
    () => buildMatugenPalette(seedHex, uniforms.opacity, activeWallpaper.accentLabel),
    [seedHex, uniforms.opacity, activeWallpaper.accentLabel]
  );

  // Sync Matugen CSS custom properties to document root
  useEffect(() => {
    const root = document.documentElement;
    root.style.setProperty('--matugen-primary', palette.primary);
    root.style.setProperty('--matugen-on-primary', palette.onPrimary);
    root.style.setProperty('--matugen-surface', palette.surfaceRgba);
    root.style.setProperty('--matugen-surface-strong', palette.surfaceStrongRgba);
    root.style.setProperty('--matugen-rim', palette.rimRgba);
    root.style.setProperty('--glass-blur', `${uniforms.blurPx}px`);
    root.style.setProperty('--glass-radius', `${uniforms.cornerRadiusPx}px`);
  }, [palette, uniforms.blurPx, uniforms.cornerRadiusPx]);

  // Extract real dominant Matugen seed from active wallpaper image or video poster frame
  useEffect(() => {
    if (!uniforms.autoExtractMatugen) return;
    let cancelled = false;
    const sampleUrl = activeWallpaper.posterUrl ?? activeWallpaper.assetUrl;
    extractSeedFromImageUrl(sampleUrl, activeWallpaper.fallbackSeed).then((hex) => {
      if (!cancelled) setSeedHex(hex);
    });
    return () => {
      cancelled = true;
    };
  }, [activeWallpaper, uniforms.autoExtractMatugen]);

  // Pause/resume live video element and recover playback when returning to the tab
  useEffect(() => {
    const el = videoRef.current;
    if (!el || activeWallpaper.kind !== 'video' || videoFailed) return;

    let interactionListenerAttached = false;
    const ensureMutedAndPlay = () => {
      el.defaultMuted = true;
      el.muted = true;
      el.playsInline = true;
      const playPromise = el.play();
      if (playPromise && typeof playPromise.catch === 'function') {
        playPromise.catch(() => {
          if (!interactionListenerAttached && !effectiveVideoPaused) {
            interactionListenerAttached = true;
            window.addEventListener('pointerdown', resumeOnInteract, { once: true });
          }
        });
      }
    };

    const resumeOnInteract = () => {
      interactionListenerAttached = false;
      if (!effectiveVideoPaused && !document.hidden) {
        ensureMutedAndPlay();
      }
    };

    const syncPlayback = () => {
      if (effectiveVideoPaused || document.hidden) {
        el.pause();
      } else {
        ensureMutedAndPlay();
      }
    };

    syncPlayback();
    document.addEventListener('visibilitychange', syncPlayback);
    return () => {
      document.removeEventListener('visibilitychange', syncPlayback);
      if (interactionListenerAttached) {
        window.removeEventListener('pointerdown', resumeOnInteract);
      }
    };
  }, [effectiveVideoPaused, activeWallpaper, videoFailed]);

  const pushNotification = useCallback((title: string, body: string) => {
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 6)}`;
    const timestamp = new Date().toLocaleTimeString('fr-CH', {
      hour: '2-digit',
      minute: '2-digit',
    });
    setNotifications((prev) => [{ id, title, body, timestamp }, ...prev].slice(0, 3));
    window.setTimeout(() => {
      setNotifications((prev) => prev.filter((n) => n.id !== id));
    }, 4200);
  }, []);

  const focusOrOpenApp = useCallback(
    (id: AppId) => {
      zCounter.current += 1;
      const nextZ = zCounter.current;
      setWindows((prev) => ({
        ...prev,
        [id]: {
          ...prev[id],
          isOpen: true,
          isMinimized: false,
          workspace: activeWorkspace,
          zIndex: nextZ,
        },
      }));
      setFocusedApp(id);
      setControlCenterOpen(false);
    },
    [activeWorkspace]
  );

  const handleSelectWallpaper = useCallback(
    (wp: WallpaperItem) => {
      setWallpaperFailed(false);
      setVideoFailed(false);
      setActiveWallpaper(wp);
      if (!uniforms.autoExtractMatugen) {
        setSeedHex(wp.fallbackSeed);
      }
      pushNotification('Wallpaper Updated', `${wp.title} (${wp.filename})`);
    },
    [uniforms.autoExtractMatugen, pushNotification]
  );

  const handleManualSeedChange = useCallback(
    (hex: string) => {
      setUniforms((prev) => ({ ...prev, autoExtractMatugen: false }));
      setSeedHex(hex);
      pushNotification('Matugen Palette Updated', `Active HCT seed set to ${hex}`);
    },
    [pushNotification]
  );

  const handleSetProfile = useCallback(
    (next: PerformanceProfile) => {
      setProfile(next);
      pushNotification('Power Profile Active', `furrytiesd switched to ${next} profile`);
    },
    [pushNotification]
  );

  const handleSetGraphicsMode = useCallback(
    (mode: GraphicsBackendMode) => {
      setGraphicsMode(mode);
      pushNotification(
        'Graphics Backend Switched',
        mode === 'vm-llvmpipe'
          ? 'VM software-GL fallback enabled (LIBGL_ALWAYS_SOFTWARE=1)'
          : 'Hardware DRM/KMS atomic modesetting active'
      );
    },
    [pushNotification]
  );

  // Global keyboard shortcuts (Alt+Space launcher, Alt+L lock, Escape closes overlays)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        setLauncherOpen(false);
        setControlCenterOpen(false);
        setBootOverlayOpen(false);
      } else if (e.altKey && e.code === 'Space') {
        e.preventDefault();
        setLauncherOpen((v) => !v);
      } else if (e.altKey && e.key.toLowerCase() === 'l') {
        e.preventDefault();
        setLocked(true);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const visibleAppTitle =
    focusedApp && windows[focusedApp].isOpen && !windows[focusedApp].isMinimized
      ? windows[focusedApp].title
      : null;

  return (
    <div className="relative w-screen h-screen overflow-hidden bg-slate-950 select-none">
      {/* Aspect-fill Live Video / Image Wallpaper Layer with graceful fallback */}
      <div className="fixed inset-0 z-0">
        {!wallpaperFailed ? (
          activeWallpaper.kind === 'video' && !videoFailed ? (
            <video
              ref={videoRef}
              key={activeWallpaper.assetUrl}
              src={activeWallpaper.assetUrl}
              poster={activeWallpaper.posterUrl}
              autoPlay
              loop
              muted
              playsInline
              preload="auto"
              disablePictureInPicture
              onLoadedData={(e) => {
                if (!effectiveVideoPaused) {
                  e.currentTarget.defaultMuted = true;
                  e.currentTarget.muted = true;
                  e.currentTarget.play().catch(() => {});
                }
              }}
              onCanPlay={(e) => {
                if (!effectiveVideoPaused) {
                  e.currentTarget.defaultMuted = true;
                  e.currentTarget.muted = true;
                  e.currentTarget.play().catch(() => {});
                }
              }}
              onError={() => {
                setVideoFailed(true);
                if (!activeWallpaper.posterUrl) {
                  setWallpaperFailed(true);
                }
              }}
              className="w-full h-full object-cover object-center transition-opacity duration-500"
            />
          ) : activeWallpaper.kind === 'live-canvas' && activeWallpaper.animationPreset ? (
            <LiveWallpaperCanvas
              key={activeWallpaper.id}
              imageUrl={activeWallpaper.assetUrl}
              title={activeWallpaper.title}
              preset={activeWallpaper.animationPreset}
              paused={effectiveVideoPaused}
              interactive
              onError={() => setWallpaperFailed(true)}
            />
          ) : (
            <img
              src={
                activeWallpaper.kind === 'video'
                  ? (activeWallpaper.posterUrl ?? activeWallpaper.assetUrl)
                  : activeWallpaper.assetUrl
              }
              alt={activeWallpaper.title}
              referrerPolicy="no-referrer"
              onError={() => setWallpaperFailed(true)}
              className="w-full h-full object-cover object-center transition-opacity duration-500"
            />
          )
        ) : (
          <div
            className="w-full h-full"
            style={{
              background:
                'radial-gradient(circle at 25% 20%, rgba(111,163,220,0.35), transparent 55%), linear-gradient(135deg, #090e17 0%, #121b2b 100%)',
            }}
          />
        )}
        <div className="absolute inset-0 bg-gradient-to-b from-slate-950/35 via-transparent to-slate-950/50 pointer-events-none" />
      </div>

      {/* Top Bar */}
      <TopBar
        activeWorkspace={activeWorkspace}
        onSelectWorkspace={setActiveWorkspace}
        activeAppTitle={visibleAppTitle}
        profile={profile}
        graphicsMode={graphicsMode}
        palette={palette}
        onToggleControlCenter={() => setControlCenterOpen((v) => !v)}
        onLockScreen={() => setLocked(true)}
      />

      {/* Notification Toasts */}
      {notifications.length > 0 && (
        <div className="fixed top-16 right-4 z-40 w-80 space-y-2 pointer-events-none">
          {notifications.map((n) => (
            <div
              key={n.id}
              className="liquid-glass-strong rounded-xl px-4 py-3 pointer-events-auto"
            >
              <div className="flex items-center justify-between gap-2 text-xs">
                <span className="font-semibold text-white">{n.title}</span>
                <span className="font-mono text-[11px] text-slate-400 tabular-nums">
                  {n.timestamp}
                </span>
              </div>
              <div className="text-xs text-slate-300 mt-1">{n.body}</div>
            </div>
          ))}
        </div>
      )}

      {/* Desktop Windows */}
      <main className="relative z-10 w-full h-full">
        {(Object.values(windows) as WindowState[]).map((win) => {
          if (win.workspace !== activeWorkspace) return null;
          return (
            <DesktopWindow
              key={win.id}
              win={win}
              isFocused={focusedApp === win.id}
              palette={palette}
              cornerRadiusPx={uniforms.cornerRadiusPx}
              onFocus={() => focusOrOpenApp(win.id)}
              onClose={() =>
                setWindows((prev) => ({
                  ...prev,
                  [win.id]: { ...prev[win.id], isOpen: false },
                }))
              }
              onMinimize={() =>
                setWindows((prev) => ({
                  ...prev,
                  [win.id]: { ...prev[win.id], isMinimized: true },
                }))
              }
              onToggleMaximize={() =>
                setWindows((prev) => ({
                  ...prev,
                  [win.id]: { ...prev[win.id], isMaximized: !prev[win.id].isMaximized },
                }))
              }
              onMove={(x, y) =>
                setWindows((prev) => ({
                  ...prev,
                  [win.id]: { ...prev[win.id], x, y },
                }))
              }
            >
              {win.id === 'settings' && (
                <SettingsApp
                  activeWallpaper={activeWallpaper}
                  palette={palette}
                  uniforms={uniforms}
                  profile={profile}
                  graphicsMode={graphicsMode}
                  videoPaused={videoPaused}
                  onToggleVideoPaused={() => {
                    setVideoPaused((prev) => {
                      const next = !prev;
                      pushNotification(
                        next ? 'Live Wallpaper Paused' : 'Live Wallpaper Resumed',
                        activeWallpaper.kind === 'live-canvas'
                          ? next
                            ? 'Live furry canvas animation paused'
                            : 'Live furry canvas animation resumed (60fps)'
                          : next
                            ? 'furryties-compositor halted ffmpeg frame decode'
                            : 'furryties-compositor resumed looping RGBA stream'
                      );
                      return next;
                    });
                  }}
                  onSelectWallpaper={handleSelectWallpaper}
                  onUpdateUniforms={(patch) =>
                    setUniforms((prev) => ({ ...prev, ...patch }))
                  }
                  onManualSeedChange={handleManualSeedChange}
                  onSetProfile={handleSetProfile}
                  onSetGraphicsMode={handleSetGraphicsMode}
                />
              )}
              {win.id === 'terminal' && (
                <TerminalApp
                  activeWallpaper={activeWallpaper}
                  palette={palette}
                  profile={profile}
                  graphicsMode={graphicsMode}
                  activeWorkspace={activeWorkspace}
                  videoPaused={effectiveVideoPaused}
                  onSelectWallpaper={handleSelectWallpaper}
                  onSetVideoPaused={setVideoPaused}
                  onManualSeedChange={handleManualSeedChange}
                  onSetProfile={handleSetProfile}
                  onNotify={pushNotification}
                />
              )}
              {win.id === 'monitor' && (
                <MonitorApp
                  palette={palette}
                  profile={profile}
                  graphicsMode={graphicsMode}
                />
              )}
              {win.id === 'files' && (
                <FilesApp
                  activeWallpaper={activeWallpaper}
                  palette={palette}
                  onSelectWallpaper={handleSelectWallpaper}
                />
              )}
            </DesktopWindow>
          );
        })}
      </main>

      {/* Bottom Dock */}
      <Dock
        windows={windows}
        focusedApp={focusedApp}
        palette={palette}
        onOpenApp={focusOrOpenApp}
        onToggleLauncher={() => setLauncherOpen((v) => !v)}
        onReplayBoot={() => setBootOverlayOpen(true)}
      />

      {/* Shell Overlays */}
      <ControlCenter
        open={controlCenterOpen}
        onClose={() => setControlCenterOpen(false)}
        profile={profile}
        graphicsMode={graphicsMode}
        palette={palette}
        activeWallpaper={activeWallpaper}
        onSetProfile={handleSetProfile}
        onSetGraphicsMode={handleSetGraphicsMode}
        onOpenSettings={() => focusOrOpenApp('settings')}
      />

      <LauncherModal
        open={launcherOpen}
        onClose={() => setLauncherOpen(false)}
        palette={palette}
        onLaunch={focusOrOpenApp}
      />

      <LockScreen
        locked={locked}
        wallpaper={activeWallpaper}
        palette={palette}
        onUnlock={() => setLocked(false)}
      />

      <BootOverlay
        open={bootOverlayOpen}
        graphicsMode={graphicsMode}
        onClose={() => setBootOverlayOpen(false)}
      />
    </div>
  );
}

export default App;
