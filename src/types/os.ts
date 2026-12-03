export type AppId = 'settings' | 'terminal' | 'monitor' | 'files';

export type PerformanceProfile = 'gaming' | 'dev-ai' | 'silent';

export type GraphicsBackendMode = 'hardware-drm' | 'vm-llvmpipe';

export type LiveAnimationPreset = 'sakura' | 'aurora' | 'fireflies' | 'cosmos' | 'rain';

export interface WallpaperItem {
  id: string;
  filename: string;
  kind: 'video' | 'live-canvas' | 'image';
  animationPreset?: LiveAnimationPreset;
  title: string;
  subtitle: string;
  systemPath: string;
  assetUrl: string;
  posterUrl?: string;
  fallbackSeed: string;
  accentLabel: string;
  resolution: string;
}

export interface MatugenPalette {
  seedHex: string;
  primary: string;
  onPrimary: string;
  primarySoft: string;
  secondary: string;
  surfaceRgba: string;
  surfaceStrongRgba: string;
  rimRgba: string;
  toneName: string;
}

export interface GlassUniforms {
  blurPx: number;
  opacity: number;
  cornerRadiusPx: number;
  autoExtractMatugen: boolean;
}

export interface WindowState {
  id: AppId;
  title: string;
  binary: string;
  isOpen: boolean;
  isMinimized: boolean;
  isMaximized: boolean;
  workspace: number;
  zIndex: number;
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface OsNotification {
  id: string;
  title: string;
  body: string;
  timestamp: string;
}

export interface VirtualFileEntry {
  path: string;
  name: string;
  dir: string;
  kind: 'video' | 'live-canvas' | 'image' | 'config' | 'script' | 'crate';
  size: string;
  summary: string;
  wallpaperId?: string;
  content?: string;
}
