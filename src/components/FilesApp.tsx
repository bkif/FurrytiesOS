import React, { useState } from 'react';
import { Box, FileCode2, Folder, Image as ImageIcon } from 'lucide-react';
import {
  BUNDLED_WALLPAPERS,
  FURRYTIES_CRATES,
  VIRTUAL_FILES,
} from '../data/furrytiesData';
import { LiveWallpaperCanvas } from './LiveWallpaperCanvas';
import type { MatugenPalette, VirtualFileEntry, WallpaperItem } from '../types/os';

interface FilesAppProps {
  activeWallpaper: WallpaperItem;
  palette: MatugenPalette;
  onSelectWallpaper: (wp: WallpaperItem) => void;
}

type FolderFilter = 'wallpapers' | 'boot-config' | 'crates';

export const FilesApp: React.FC<FilesAppProps> = ({
  activeWallpaper,
  palette,
  onSelectWallpaper,
}) => {
  const [section, setSection] = useState<FolderFilter>('wallpapers');
  const [selectedFile, setSelectedFile] = useState<VirtualFileEntry>(VIRTUAL_FILES[0]);
  const [failedVideoUrl, setFailedVideoUrl] = useState<string | null>(null);

  const isWallpaperFile = (f: VirtualFileEntry) =>
    f.kind === 'image' || f.kind === 'video' || f.kind === 'live-canvas';

  const filteredFiles =
    section === 'wallpapers'
      ? VIRTUAL_FILES.filter(isWallpaperFile)
      : VIRTUAL_FILES.filter((f) => !isWallpaperFile(f));

  const previewWallpaper = selectedFile.wallpaperId
    ? BUNDLED_WALLPAPERS.find((w) => w.id === selectedFile.wallpaperId)
    : undefined;

  return (
    <div className="h-full flex flex-col sm:flex-row">
      {/* Places Sidebar */}
      <aside className="sm:w-52 border-b sm:border-b-0 sm:border-r border-white/10 p-4 flex sm:flex-col gap-1.5 shrink-0">
        {(
          [
            { id: 'wallpapers', label: 'Wallpapers', icon: ImageIcon },
            { id: 'boot-config', label: 'ArchISO & Boot', icon: FileCode2 },
            { id: 'crates', label: 'Rust Crates (15)', icon: Box },
          ] as const
        ).map(({ id, label, icon: Icon }) => {
          const active = section === id;
          return (
            <button
              key={id}
              type="button"
              onClick={() => {
                setSection(id);
                if (id === 'wallpapers') {
                  const firstWp = VIRTUAL_FILES.find(isWallpaperFile) ?? VIRTUAL_FILES[0];
                  setSelectedFile(firstWp);
                }
                if (id === 'boot-config') {
                  const firstCfg =
                    VIRTUAL_FILES.find((f) => !isWallpaperFile(f)) ?? VIRTUAL_FILES[0];
                  setSelectedFile(firstCfg);
                }
              }}
              className={`px-3 py-2.5 rounded-lg text-left text-xs font-medium flex items-center gap-2.5 transition-colors whitespace-nowrap shrink-0 ${
                active
                  ? 'bg-white/14 text-white'
                  : 'text-slate-400 hover:text-white hover:bg-white/6'
              }`}
            >
              <span style={active ? { color: palette.primary } : undefined}>
                <Icon className="w-4 h-4 shrink-0" />
              </span>
              <span>{label}</span>
            </button>
          );
        })}
      </aside>

      {/* Main Content */}
      {section === 'crates' ? (
        <div className="flex-1 p-5 overflow-y-auto">
          <div className="mb-4">
            <h2 className="text-sm font-semibold text-white">Rebranded Rust Workspace Crates</h2>
            <p className="text-xs text-slate-400 mt-0.5">
              All 15 workspace packages under crates/ migrated to FurrytiesOS naming.
            </p>
          </div>
          <div className="border border-white/10 rounded-xl overflow-hidden">
            <table className="w-full text-left text-xs">
              <thead className="bg-white/[0.04] text-slate-400 border-b border-white/10">
                <tr>
                  <th className="py-2.5 px-4 font-medium">Crate</th>
                  <th className="py-2.5 px-4 font-medium">Kind</th>
                  <th className="py-2.5 px-4 font-medium">Role</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-white/8">
                {FURRYTIES_CRATES.map((crate) => (
                  <tr key={crate.name} className="hover:bg-white/[0.03]">
                    <td className="py-2.5 px-4 font-mono text-white whitespace-nowrap">
                      {crate.name}
                    </td>
                    <td className="py-2.5 px-4 text-slate-400 whitespace-nowrap">{crate.kind}</td>
                    <td className="py-2.5 px-4 text-slate-300">{crate.role}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      ) : (
        <div className="flex-1 flex flex-col lg:flex-row min-h-0">
          {/* File list */}
          <div className="lg:w-72 border-b lg:border-b-0 lg:border-r border-white/10 p-3 overflow-y-auto space-y-1 shrink-0">
            <div className="px-2 py-1.5 text-[11px] font-mono text-slate-400 flex items-center gap-1.5">
              <Folder className="w-3.5 h-3.5" />
              <span className="truncate">
                {section === 'wallpapers'
                  ? '/usr/share/backgrounds/furryties'
                  : '/archiso-profile/airootfs'}
              </span>
            </div>
            {filteredFiles.map((file) => {
              const isSelected = file.path === selectedFile.path;
              return (
                <button
                  key={file.path}
                  type="button"
                  onClick={() => setSelectedFile(file)}
                  className={`w-full text-left px-3 py-2.5 rounded-lg transition-colors flex items-center justify-between gap-2 ${
                    isSelected
                      ? 'bg-white/14 text-white'
                      : 'text-slate-300 hover:bg-white/6 hover:text-white'
                  }`}
                >
                  <span className="font-mono text-xs truncate">{file.name}</span>
                  <span className="font-mono text-[11px] text-slate-400 tabular-nums shrink-0">
                    {file.size}
                  </span>
                </button>
              );
            })}
          </div>

          {/* Preview Pane */}
          <div className="flex-1 p-5 overflow-y-auto space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/10 pb-3">
              <div className="min-w-0">
                <div className="font-mono text-xs text-white truncate">{selectedFile.path}</div>
                <div className="text-xs text-slate-400 mt-0.5">{selectedFile.summary}</div>
              </div>
              {previewWallpaper && (
                <button
                  type="button"
                  onClick={() => onSelectWallpaper(previewWallpaper)}
                  className="px-3.5 py-2 rounded-lg text-xs font-semibold text-slate-950 transition-opacity hover:opacity-90 whitespace-nowrap shrink-0"
                  style={{ backgroundColor: palette.primary }}
                >
                  {activeWallpaper.id === previewWallpaper.id
                    ? 'Active Wallpaper'
                    : 'Set as Wallpaper'}
                </button>
              )}
            </div>

            {previewWallpaper ? (
              <div className="space-y-3">
                <div className="relative aspect-video rounded-xl overflow-hidden border border-white/15 bg-slate-900">
                  {previewWallpaper.kind === 'video' &&
                  failedVideoUrl !== previewWallpaper.assetUrl ? (
                    <video
                      key={previewWallpaper.assetUrl}
                      src={previewWallpaper.assetUrl}
                      poster={previewWallpaper.posterUrl}
                      autoPlay
                      loop
                      muted
                      playsInline
                      preload="auto"
                      disablePictureInPicture
                      onLoadedData={(e) => {
                        e.currentTarget.defaultMuted = true;
                        e.currentTarget.muted = true;
                        e.currentTarget.play().catch(() => {});
                      }}
                      onError={() => setFailedVideoUrl(previewWallpaper.assetUrl)}
                      className="w-full h-full object-cover"
                    />
                  ) : previewWallpaper.kind === 'live-canvas' &&
                    previewWallpaper.animationPreset ? (
                    <LiveWallpaperCanvas
                      key={previewWallpaper.id}
                      imageUrl={previewWallpaper.assetUrl}
                      title={previewWallpaper.title}
                      preset={previewWallpaper.animationPreset}
                    />
                  ) : (
                    <img
                      src={previewWallpaper.posterUrl ?? previewWallpaper.assetUrl}
                      alt={previewWallpaper.title}
                      referrerPolicy="no-referrer"
                      className="w-full h-full object-cover"
                    />
                  )}
                  {(previewWallpaper.kind === 'video' ||
                    previewWallpaper.kind === 'live-canvas') && (
                    <span
                      className="absolute top-2.5 left-2.5 px-2 py-0.5 rounded text-[10px] font-mono font-semibold tracking-wider text-slate-950"
                      style={{ backgroundColor: palette.primary }}
                    >
                      {previewWallpaper.kind === 'video' ? 'LIVE VIDEO' : 'LIVE ART'}
                    </span>
                  )}
                </div>
                <div className="text-xs text-slate-300 flex items-center gap-2">
                  <span className="font-medium text-white">{previewWallpaper.title}</span>
                  <span className="text-slate-500">·</span>
                  <span>{previewWallpaper.accentLabel}</span>
                  <span className="text-slate-500">·</span>
                  <span className="font-mono tabular-nums">{previewWallpaper.resolution}</span>
                </div>
              </div>
            ) : (
              <pre className="p-4 rounded-xl bg-slate-950/70 border border-white/10 font-mono text-xs text-slate-200 overflow-x-auto leading-relaxed">
                {selectedFile.content}
              </pre>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
