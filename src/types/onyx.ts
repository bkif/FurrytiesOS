export type PerformanceProfile = 'gaming' | 'dev-ai' | 'silent';

export type GlassPreset =
  | 'frosted-obsidian'
  | 'crystal-daylight'
  | 'ultra-clear'
  | 'high-contrast'
  | 'gaming-hud'
  | 'deep-focus';

export type SchemeVariant =
  | 'tonal-spot'
  | 'vibrant'
  | 'expressive'
  | 'fidelity'
  | 'monochrome'
  | 'content'
  | 'rainbow';

export type LayoutMode = 'bsp' | 'master-stack' | 'floating';

export type AppId =
  | 'onyx-term'
  | 'onyx-files'
  | 'onyx-code'
  | 'onyx-monitor'
  | 'onyx-pkg'
  | 'onyx-ai'
  | 'onyx-settings';

export interface GlassMaterialProfile {
  tintAlpha: number;
  accentTintMix: number;
  specularRimAlpha: number;
  shadowAlpha: number;
  blurRadius: number;
  refractionIor: number;
  chromaticOffset: number;
  cornerRadius: number;
  noiseGrainStrength: number;
  backdropSaturation: number;
  kawasePasses: number;
}

export interface WallpaperOption {
  id: string;
  name: string;
  path: string;
  imageUrl: string;
  seedHex: string;
  preferredDark: boolean;
  description: string;
}

export interface ResolvedTheme {
  seedHex: string;
  darkMode: boolean;
  variant: SchemeVariant;
  preset: GlassPreset;
  primary: string;
  onPrimary: string;
  primaryContainer: string;
  onPrimaryContainer: string;
  secondary: string;
  tertiary: string;
  surface: string;
  surfaceContainer: string;
  onSurface: string;
  onSurfaceVariant: string;
  outline: string;
  error: string;
  success: string;
  warning: string;
  glass: GlassMaterialProfile;
  ansi16: string[];
}

export interface DesktopWindow {
  id: number;
  appId: AppId;
  title: string;
  workspaceId: number;
  focused: boolean;
  minimized: boolean;
  fullscreen: boolean;
  floating: boolean;
  x: number;
  y: number;
  width: number;
  height: number;
  zIndex: number;
}

export interface CpuCoreMetric {
  coreId: number;
  usagePercent: number;
  freqMhz: number;
}

export interface HardwareMetrics {
  cpuTotalPercent: number;
  cpuAvgFreqMhz: number;
  governor: string;
  cores: CpuCoreMetric[];
  loadAvg: [number, number, number];
  ramUsedGiB: number;
  ramTotalGiB: number;
  swapUsedGiB: number;
  swapTotalGiB: number;
  diskReadMiBs: number;
  diskWriteMiBs: number;
  gpuName: string;
  gpuDriver: string;
  gpuUtilPercent: number;
  vramUsedMiB: number;
  vramTotalMiB: number;
  gpuTempC: number;
  gpuPowerW: number;
  gpuLimitW: number;
  netRxMbps: number;
  netTxMbps: number;
  uptimeSecs: number;
}

export interface ProcessEntry {
  pid: number;
  ppid: number;
  name: string;
  user: string;
  state: 'Running' | 'Sleeping' | 'Idle';
  cpuPercent: number;
  memMiB: number;
  threads: number;
  command: string;
}

export interface NotificationItem {
  id: string;
  appName: string;
  title: string;
  body: string;
  urgency: 'low' | 'normal' | 'critical';
  createdAt: number;
  read: boolean;
}

export interface OsdEvent {
  id: number;
  kind: 'volume' | 'brightness' | 'profile' | 'keymap' | 'layout';
  label: string;
  value?: number;
  detail?: string;
}

export interface VirtualFileNode {
  path: string;
  name: string;
  kind: 'dir' | 'file';
  sizeBytes: number;
  modified: string;
  permissions: string;
  gitStatus?: 'M' | 'A' | 'U' | 'clean';
  language?: string;
  content?: string;
}

export interface PackageEntry {
  name: string;
  version: string;
  newVersion?: string;
  repo: 'onyx-core' | 'core' | 'extra' | 'aur';
  description: string;
  installed: boolean;
  sizeMiB: number;
  dependencies: string[];
  maintainer: string;
}

export interface BtrfsSnapshot {
  id: string;
  label: string;
  timestamp: string;
  trigger: string;
  sizeMiB: number;
}
