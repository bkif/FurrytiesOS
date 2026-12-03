import React, { useState } from 'react';
import { Check, Cpu, Image as ImageIcon, Layers, Pause, Play, ShieldCheck } from 'lucide-react';
import { BOOT_DIAGNOSTICS, BUNDLED_WALLPAPERS } from '../data/furrytiesData';
import type {
  GlassUniforms,
  GraphicsBackendMode,
  MatugenPalette,
  PerformanceProfile,
  WallpaperItem,
} from '../types/os';

interface SettingsAppProps {
  activeWallpaper: WallpaperItem;
  palette: MatugenPalette;
  uniforms: GlassUniforms;
  profile: PerformanceProfile;
  graphicsMode: GraphicsBackendMode;
  videoPaused: boolean;
  onToggleVideoPaused: () => void;
  onSelectWallpaper: (wp: WallpaperItem) => void;
  onUpdateUniforms: (patch: Partial<GlassUniforms>) => void;
  onManualSeedChange: (hex: string) => void;
  onSetProfile: (profile: PerformanceProfile) => void;
  onSetGraphicsMode: (mode: GraphicsBackendMode) => void;
}

type SettingsTab = 'wallpapers' | 'glass' | 'boot';
type WallpaperFilter = 'all' | 'video' | 'live-canvas' | 'image';

export const SettingsApp: React.FC<SettingsAppProps> = ({
  activeWallpaper,
  palette,
  uniforms,
  profile,
  graphicsMode,
  videoPaused,
  onToggleVideoPaused,
  onSelectWallpaper,
  onUpdateUniforms,
  onManualSeedChange,
  onSetProfile,
  onSetGraphicsMode,
}) => {
  const [tab, setTab] = useState<SettingsTab>('wallpapers');
  const [wpFilter, setWpFilter] = useState<WallpaperFilter>('all');

  const visibleWallpapers =
    wpFilter === 'all'
      ? BUNDLED_WALLPAPERS
      : BUNDLED_WALLPAPERS.filter((w) => w.kind === wpFilter);

  const liveVideoCount = BUNDLED_WALLPAPERS.filter((w) => w.kind === 'video').length;
  const liveCanvasCount = BUNDLED_WALLPAPERS.filter((w) => w.kind === 'live-canvas').length;
  const staticCount = BUNDLED_WALLPAPERS.filter((w) => w.kind === 'image').length;
  const isLiveActive =
    activeWallpaper.kind === 'video' || activeWallpaper.kind === 'live-canvas';

  const navItems: Array<{
    id: SettingsTab;
    label: string;
    icon: React.ComponentType<{ className?: string; style?: React.CSSProperties }>;
  }> = [
    { id: 'wallpapers', label: 'Wallpapers & Matugen', icon: ImageIcon },
    { id: 'glass', label: 'Liquid Glass Shader', icon: Layers },
    { id: 'boot', label: 'Boot & VM Graphics', icon: ShieldCheck },
  ];

  return (
    <div className="h-full flex flex-col sm:flex-row">
      {/* Sidebar */}
      <aside className="sm:w-56 border-b sm:border-b-0 sm:border-r border-white/10 p-4 flex sm:flex-col gap-1.5 shrink-0">
        {navItems.map(({ id, label, icon: Icon }) => {
          const active = tab === id;
          return (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`px-3 py-2.5 rounded-lg text-left text-xs font-medium flex items-center gap-2.5 transition-colors whitespace-nowrap shrink-0 ${
                active
                  ? 'bg-white/14 text-white'
                  : 'text-slate-400 hover:text-slate-100 hover:bg-white/6'
              }`}
            >
              <Icon
                className="w-4 h-4 shrink-0"
                style={active ? { color: palette.primary } : undefined}
              />
              <span>{label}</span>
            </button>
          );
        })}

        <div className="hidden sm:block mt-auto pt-4 border-t border-white/10 text-xs text-slate-400 space-y-1">
          <div className="font-medium text-slate-200">FurrytiesOS Rolling</div>
          <div className="font-mono text-[11px] text-slate-400">/usr/share/backgrounds/furryties</div>
        </div>
      </aside>

      {/* Content */}
      <div className="flex-1 p-6 overflow-y-auto space-y-6">
        {tab === 'wallpapers' && (
          <>
            <div className="flex flex-wrap items-end justify-between gap-4 border-b border-white/10 pb-4">
              <div>
                <h2 className="text-lg font-semibold text-white">Desktop Wallpapers</h2>
                <p className="text-xs text-slate-400 mt-1">
                  Bundled in /usr/share/backgrounds/furryties with live Matugen HCT color extraction.
                </p>
              </div>
              <div className="flex items-center gap-3 text-xs text-slate-300">
                <span
                  className="inline-block h-4 w-4 rounded border border-white/25"
                  style={{ backgroundColor: palette.primary }}
                  aria-hidden="true"
                />
                <span className="font-mono tabular-nums">{palette.seedHex}</span>
                <span className="text-slate-500">·</span>
                <span>{palette.toneName}</span>
              </div>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="inline-flex items-center gap-1 p-1 rounded-lg bg-white/8">
                {(
                  [
                    { id: 'all', label: `All (${BUNDLED_WALLPAPERS.length})` },
                    { id: 'video', label: `Live Video (${liveVideoCount})` },
                    { id: 'live-canvas', label: `Live Furry (${liveCanvasCount})` },
                    { id: 'image', label: `Static (${staticCount})` },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => setWpFilter(item.id)}
                    className={`px-3 py-1.5 rounded-md text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                      wpFilter === item.id
                        ? 'text-slate-950 font-semibold'
                        : 'text-slate-300 hover:text-white'
                    }`}
                    style={
                      wpFilter === item.id ? { backgroundColor: palette.primary } : undefined
                    }
                  >
                    {item.label}
                  </button>
                ))}
              </div>
              <span className="text-xs text-slate-400">
                {liveVideoCount + liveCanvasCount} animated live wallpapers ready
              </span>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-4">
              {visibleWallpapers.map((wp) => {
                const isSelected = wp.id === activeWallpaper.id;
                const thumbSrc = wp.posterUrl ?? wp.assetUrl;
                return (
                  <button
                    key={wp.id}
                    type="button"
                    onClick={() => onSelectWallpaper(wp)}
                    className={`group text-left rounded-xl overflow-hidden border transition-all duration-150 focus-visible:outline-2 focus-visible:outline-white ${
                      isSelected
                        ? 'bg-white/10 border-white/35'
                        : 'bg-white/[0.03] border-white/10 hover:border-white/25'
                    }`}
                  >
                    <div className="relative aspect-video bg-slate-900 overflow-hidden">
                      <img
                        src={thumbSrc}
                        alt={wp.title}
                        referrerPolicy="no-referrer"
                        className="w-full h-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                      />
                      <div className="absolute inset-0 bg-gradient-to-t from-black/75 via-transparent to-transparent" />
                      {(wp.kind === 'video' || wp.kind === 'live-canvas') && (
                        <span
                          className="absolute top-2 left-2 px-1.5 py-0.5 rounded text-[10px] font-mono font-semibold tracking-wider text-slate-950"
                          style={{ backgroundColor: palette.primary }}
                        >
                          {wp.kind === 'video' ? 'LIVE VIDEO' : 'LIVE ART'}
                        </span>
                      )}
                      {isSelected && (
                        <span
                          className="absolute top-2 right-2 h-6 w-6 rounded-full flex items-center justify-center text-slate-950"
                          style={{ backgroundColor: palette.primary }}
                          aria-label="Active wallpaper"
                        >
                          <Check className="w-3.5 h-3.5" />
                        </span>
                      )}
                      <span className="absolute bottom-2 left-2.5 font-mono text-[11px] text-white/90">
                        {wp.filename}
                      </span>
                    </div>
                    <div className="p-3 space-y-1">
                      <div className="text-sm font-medium text-white truncate">{wp.title}</div>
                      <div className="text-xs text-slate-400 flex items-center gap-1.5">
                        <span className="truncate">{wp.accentLabel}</span>
                        <span aria-hidden="true">·</span>
                        <span className="font-mono tabular-nums truncate">{wp.resolution}</span>
                      </div>
                    </div>
                  </button>
                );
              })}
            </div>

            {isLiveActive && (
              <div className="pt-2 border-t border-white/10 flex flex-wrap items-center justify-between gap-4">
                <div>
                  <div className="text-sm font-medium text-white">
                    {activeWallpaper.kind === 'live-canvas'
                      ? 'Live Furry Canvas Animation'
                      : 'Live Video Wallpaper Playback'}
                  </div>
                  <div className="text-xs text-slate-400">
                    {activeWallpaper.kind === 'live-canvas'
                      ? 'Real-time 60fps atmospheric particle & parallax engine. Honors reduced motion and lockscreen pause.'
                      : `Managed ffmpeg loop (${graphicsMode === 'vm-llvmpipe' ? '1280×720 @ 24fps VM cap' : '1920×1080 @ 30fps GPU'}). Auto-pauses when locked.`}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={onToggleVideoPaused}
                  className="px-3.5 py-2 rounded-lg text-xs font-semibold text-slate-950 flex items-center gap-2 transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
                  style={{ backgroundColor: palette.primary }}
                >
                  {videoPaused ? <Play className="w-3.5 h-3.5" /> : <Pause className="w-3.5 h-3.5" />}
                  <span>{videoPaused ? 'Resume Animation' : 'Pause Animation'}</span>
                </button>
              </div>
            )}

            <div className="pt-2 border-t border-white/10 flex flex-wrap items-center justify-between gap-4">
              <div>
                <div className="text-sm font-medium text-white">Auto-extract Matugen HCT seed</div>
                <div className="text-xs text-slate-400">
                  Synchronize top bar, dock, and focus accents when switching wallpapers.
                </div>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={uniforms.autoExtractMatugen}
                onClick={() =>
                  onUpdateUniforms({ autoExtractMatugen: !uniforms.autoExtractMatugen })
                }
                className={`h-7 w-12 rounded-full transition-colors p-0.5 flex items-center ${
                  uniforms.autoExtractMatugen ? '' : 'bg-white/15'
                }`}
                style={
                  uniforms.autoExtractMatugen ? { backgroundColor: palette.primary } : undefined
                }
              >
                <span
                  className={`h-6 w-6 rounded-full bg-slate-950 transition-transform ${
                    uniforms.autoExtractMatugen ? 'translate-x-5' : 'translate-x-0'
                  }`}
                />
              </button>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-4 pt-2 border-t border-white/10">
              <div>
                <div className="text-sm font-medium text-white">Custom HCT Seed Override</div>
                <div className="text-xs text-slate-400">
                  Pick a manual accent seed or click a wallpaper above to re-derive automatically.
                </div>
              </div>
              <div className="flex items-center gap-2">
                {['#E8A2B8', '#6FA3DC', '#45C4B0', '#E0A152', '#C792EA', '#E07A7A'].map((hex) => (
                  <button
                    key={hex}
                    type="button"
                    onClick={() => onManualSeedChange(hex)}
                    aria-label={`Apply seed color ${hex}`}
                    className={`h-7 w-7 rounded-lg border transition-transform hover:scale-105 ${
                      palette.seedHex === hex ? 'border-white scale-105' : 'border-white/20'
                    }`}
                    style={{ backgroundColor: hex }}
                  />
                ))}
              </div>
            </div>
          </>
        )}

        {tab === 'glass' && (
          <div className="space-y-6">
            <div className="border-b border-white/10 pb-4">
              <h2 className="text-lg font-semibold text-white">Liquid Glass Shader Tuner</h2>
              <p className="text-xs text-slate-400 mt-1">
                Real-time compositor parameters matching furryties-ui GLES3 / Dual-Kawase uniforms.
              </p>
            </div>

            <div className="space-y-5 max-w-xl">
              <label className="block space-y-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium text-slate-200">Dual-Kawase Blur Radius</span>
                  <span className="font-mono tabular-nums text-slate-300">
                    {uniforms.blurPx} px
                  </span>
                </div>
                <input
                  type="range"
                  min={4}
                  max={44}
                  value={uniforms.blurPx}
                  onChange={(e) => onUpdateUniforms({ blurPx: Number(e.target.value) })}
                  className="w-full accent-sky-400 cursor-pointer"
                />
              </label>

              <label className="block space-y-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium text-slate-200">Obsidian Surface Opacity</span>
                  <span className="font-mono tabular-nums text-slate-300">
                    {Math.round(uniforms.opacity * 100)}%
                  </span>
                </div>
                <input
                  type="range"
                  min={48}
                  max={88}
                  value={Math.round(uniforms.opacity * 100)}
                  onChange={(e) => onUpdateUniforms({ opacity: Number(e.target.value) / 100 })}
                  className="w-full accent-sky-400 cursor-pointer"
                />
              </label>

              <label className="block space-y-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium text-slate-200">Window Corner Radius</span>
                  <span className="font-mono tabular-nums text-slate-300">
                    {uniforms.cornerRadiusPx} px
                  </span>
                </div>
                <input
                  type="range"
                  min={8}
                  max={24}
                  value={uniforms.cornerRadiusPx}
                  onChange={(e) => onUpdateUniforms({ cornerRadiusPx: Number(e.target.value) })}
                  className="w-full accent-sky-400 cursor-pointer"
                />
              </label>
            </div>
          </div>
        )}

        {tab === 'boot' && (
          <div className="space-y-6">
            <div className="border-b border-white/10 pb-4">
              <h2 className="text-lg font-semibold text-white">Live ISO Boot & VM Graphics</h2>
              <p className="text-xs text-slate-400 mt-1">
                Verified ArchISO fixes for VirtualBox VMSVGA, QEMU/KVM, and bare-metal UEFI boot.
              </p>
            </div>

            {/* Graphics Mode Switcher */}
            <div className="flex flex-wrap items-center justify-between gap-4 pb-4 border-b border-white/10">
              <div>
                <div className="text-sm font-medium text-white flex items-center gap-2">
                  <Cpu className="w-4 h-4 text-slate-300" />
                  <span>Compositor Render Backend</span>
                </div>
                <div className="text-xs text-slate-400 mt-0.5">
                  Switches between hardware DRM/KMS atomic modesetting and VM llvmpipe software GL.
                </div>
              </div>
              <div className="flex items-center gap-1 p-1 rounded-lg bg-white/8">
                {(
                  [
                    { id: 'hardware-drm', label: 'Hardware DRM/KMS' },
                    { id: 'vm-llvmpipe', label: 'VM llvmpipe SW-GL' },
                  ] as const
                ).map((item) => (
                  <button
                    key={item.id}
                    type="button"
                    onClick={() => onSetGraphicsMode(item.id)}
                    className={`px-3 py-1.5 rounded-md text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                      graphicsMode === item.id
                        ? 'text-slate-950 font-semibold'
                        : 'text-slate-300 hover:text-white'
                    }`}
                    style={
                      graphicsMode === item.id ? { backgroundColor: palette.primary } : undefined
                    }
                  >
                    {item.label}
                  </button>
                ))}
              </div>
            </div>

            {/* Performance Profile */}
            <div className="flex flex-wrap items-center justify-between gap-4 pb-4 border-b border-white/10">
              <div>
                <div className="text-sm font-medium text-white">furrytiesd Power Profile</div>
                <div className="text-xs text-slate-400 mt-0.5">
                  Propagated via /run/furrytiesd.sock to CPU governor and thermal policy.
                </div>
              </div>
              <div className="flex items-center gap-1 p-1 rounded-lg bg-white/8">
                {(
                  [
                    { id: 'gaming', label: 'Gaming' },
                    { id: 'dev-ai', label: 'Dev-AI' },
                    { id: 'silent', label: 'Silent' },
                  ] as const
                ).map((p) => (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => onSetProfile(p.id)}
                    className={`px-3 py-1.5 rounded-md text-xs font-medium transition-colors whitespace-nowrap shrink-0 ${
                      profile === p.id
                        ? 'text-slate-950 font-semibold'
                        : 'text-slate-300 hover:text-white'
                    }`}
                    style={profile === p.id ? { backgroundColor: palette.primary } : undefined}
                  >
                    {p.label}
                  </button>
                ))}
              </div>
            </div>

            {/* Boot Readiness Audit */}
            <div className="space-y-3">
              <div className="text-xs font-medium text-slate-300">
                ArchISO Live Boot Safeguards
              </div>
              <div className="divide-y divide-white/10 border border-white/10 rounded-xl overflow-hidden">
                {BOOT_DIAGNOSTICS.map((item) => (
                  <div
                    key={item.id}
                    className="px-4 py-3 flex items-start justify-between gap-4 bg-white/[0.02]"
                  >
                    <div className="space-y-0.5">
                      <div className="text-sm font-medium text-white">{item.label}</div>
                      <div className="text-xs text-slate-400 leading-relaxed">{item.detail}</div>
                    </div>
                    <span className="text-xs font-medium text-emerald-400 whitespace-nowrap shrink-0">
                      {item.status}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
