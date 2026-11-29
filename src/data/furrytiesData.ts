import defaultWallpaper from '../assets/images/furryties_default_1795959495382.jpg';
import midnightWallpaper from '../assets/images/furryties_01_1795959497198.jpg';
import autumnWallpaper from '../assets/images/furryties_02_1795959498459.jpg';
import type { VirtualFileEntry, WallpaperItem } from '../types/os';

export const BUNDLED_WALLPAPERS: WallpaperItem[] = [
  {
    id: 'default',
    filename: 'default.jpg',
    title: 'Alpine Twilight Overlook',
    subtitle: 'Default FurrytiesOS hero artwork · Swiss twilight slate & lantern amber',
    systemPath: '/usr/share/backgrounds/furryties/default.jpg',
    assetUrl: defaultWallpaper,
    fallbackSeed: '#6FA3DC',
    accentLabel: 'Alpine Slate',
    resolution: '2752 × 1536',
  },
  {
    id: 'furryties-01',
    filename: 'furryties-01.jpg',
    title: 'Glacial Aurora Tarn',
    subtitle: 'Midnight mountain conifer reflection · Deep obsidian & aurora teal',
    systemPath: '/usr/share/backgrounds/furryties/furryties-01.jpg',
    assetUrl: midnightWallpaper,
    fallbackSeed: '#45C4B0',
    accentLabel: 'Aurora Teal',
    resolution: '2752 × 1536',
  },
  {
    id: 'furryties-02',
    filename: 'furryties-02.jpg',
    title: 'Autumn Larch Conservatory',
    subtitle: 'Golden-hour alpine timber conservatory · Warm ochre & larch sage',
    systemPath: '/usr/share/backgrounds/furryties/furryties-02.jpg',
    assetUrl: autumnWallpaper,
    fallbackSeed: '#E0A152',
    accentLabel: 'Larch Amber',
    resolution: '2752 × 1536',
  },
];

export const FURRYTIES_CRATES = [
  { name: 'furryties-ipc', kind: 'Library', role: 'Length-prefixed Unix socket bus & backoff reconnect' },
  { name: 'furrytiesd', kind: 'Binary', role: 'Telemetry daemon with VM-safe GPU/thermal fallbacks' },
  { name: 'furryties-ctl', kind: 'Binary', role: 'CLI controller for theme, wallpaper, modes & status' },
  { name: 'furryties-theme', kind: 'Library', role: 'CAM16/HCT Matugen color engine & glass uniforms' },
  { name: 'furryties-ui', kind: 'Library', role: 'Flexbox layout, spring physics, fontdue & GLES3 shaders' },
  { name: 'furryties-compositor', kind: 'Binary', role: 'Wayland compositor with DRM/KMS & llvmpipe fallback' },
  { name: 'furryties-shell', kind: 'Binary', role: 'Layer-shell top bar, dock, wallpaper & lockscreen' },
  { name: 'furryties-term', kind: 'Binary', role: 'GPU-accelerated PTY terminal with ANSI & splits' },
  { name: 'furryties-files', kind: 'Binary', role: 'Native file manager with git2 status & preview pane' },
  { name: 'furryties-monitor', kind: 'Binary', role: '300-sample ring buffer telemetry & process inspector' },
  { name: 'furryties-setup', kind: 'Binary', role: 'Ratatui GPT/EFI/Btrfs & systemd-boot TUI installer' },
  { name: 'furryties-code', kind: 'Binary', role: 'Liquid Glass rope-buffer editor with LSP support' },
  { name: 'furryties-pkg', kind: 'Binary', role: 'Arch/AUR package manager with Btrfs rollback hooks' },
  { name: 'furryties-settings', kind: 'Binary', role: 'System settings, wallpaper gallery & shader tuner' },
  { name: 'furryties-ai', kind: 'Binary', role: 'Local Ollama streaming client & IPC action bridge' },
] as const;

export const BOOT_DIAGNOSTICS = [
  {
    id: 'firstboot',
    label: 'Non-interactive systemd-firstboot',
    detail: 'Pre-populated /etc/hostname, locale.conf (fr_CH.UTF-8), vconsole.conf, 0-byte machine-id, and Europe/Zurich symlink.',
    status: 'Configured',
  },
  {
    id: 'autologin',
    label: 'Unlocked live user & tty1 autologin',
    detail: 'Passwordless root & furryties accounts in /etc/shadow, wheel NOPASSWD sudoers, and getty@tty1 autologin drop-in.',
    status: 'Configured',
  },
  {
    id: 'vm-gl',
    label: 'VirtualBox / QEMU software-GL fallback',
    detail: 'Auto-detects missing /dev/dri/renderD128 or hypervisor in .bash_profile and exports llvmpipe + WLR software renderer.',
    status: 'Configured',
  },
  {
    id: 'ipc-backoff',
    label: 'Daemon & compositor boot synchronization',
    detail: 'Bounded retry/backoff in furryties-session and furryties-shell waits cleanly for furrytiesd.sock and WAYLAND_DISPLAY.',
    status: 'Configured',
  },
] as const;

export const VIRTUAL_FILES: VirtualFileEntry[] = [
  {
    path: '/usr/share/backgrounds/furryties/default.jpg',
    name: 'default.jpg',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'image',
    size: '673 KiB',
    summary: 'Default FurrytiesOS wallpaper (Alpine Twilight Overlook)',
    wallpaperId: 'default',
  },
  {
    path: '/usr/share/backgrounds/furryties/furryties-01.jpg',
    name: 'furryties-01.jpg',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'image',
    size: '789 KiB',
    summary: 'Bundled wallpaper (Glacial Aurora Tarn)',
    wallpaperId: 'furryties-01',
  },
  {
    path: '/usr/share/backgrounds/furryties/furryties-02.jpg',
    name: 'furryties-02.jpg',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'image',
    size: '865 KiB',
    summary: 'Bundled wallpaper (Autumn Larch Conservatory)',
    wallpaperId: 'furryties-02',
  },
  {
    path: '/etc/os-release',
    name: 'os-release',
    dir: '/etc',
    kind: 'config',
    size: '158 B',
    summary: 'FurrytiesOS distribution identity',
    content: `NAME="FurrytiesOS"
PRETTY_NAME="FurrytiesOS"
ID=furryties
ID_LIKE=arch
BUILD_ID=rolling
ANSI_COLOR="38;2;111;163;220"
HOME_URL="https://github.com/bkif/myos"`,
  },
  {
    path: '/etc/systemd/system/getty@tty1.service.d/autologin.conf',
    name: 'autologin.conf',
    dir: '/etc/systemd/system/getty@tty1.service.d',
    kind: 'config',
    size: '104 B',
    summary: 'Passwordless tty1 autologin drop-in for live user furryties',
    content: `[Service]
ExecStart=
ExecStart=-/sbin/agetty -o '-p -f -- \\\\u' --noclear --autologin furryties %I $TERM`,
  },
  {
    path: '/home/furryties/.bash_profile',
    name: '.bash_profile',
    dir: '/home/furryties',
    kind: 'script',
    size: '962 B',
    summary: 'Auto-starts Wayland session on tty1 with VM llvmpipe fallback',
    content: `# FurrytiesOS live session auto-launcher on tty1
if [[ -z "\${DISPLAY:-}" && -z "\${WAYLAND_DISPLAY:-}" && "\${XDG_VTNR:-}" == "1" ]]; then
    export XDG_RUNTIME_DIR="\${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    mkdir -p "\${XDG_RUNTIME_DIR}" && chmod 700 "\${XDG_RUNTIME_DIR}"

    VIRT_TYPE="$(systemd-detect-virt 2>/dev/null || echo none)"
    if [[ ! -e /dev/dri/renderD128 ]] || [[ "\${VIRT_TYPE}" == "oracle" ]]; then
        export LIBGL_ALWAYS_SOFTWARE=1
        export WLR_RENDERER_ALLOW_SOFTWARE=1
        export GALLIUM_DRIVER=llvmpipe
    fi

    exec /usr/local/bin/furryties-session
fi`,
  },
  {
    path: '/home/furryties/.config/furryties/theme.toml',
    name: 'theme.toml',
    dir: '/home/furryties/.config/furryties',
    kind: 'config',
    size: '198 B',
    summary: 'Default wallpaper & Matugen HCT extraction settings',
    content: `wallpaper = "/usr/share/backgrounds/furryties/default.jpg"
wallpaper_dir = "/usr/share/backgrounds/furryties"
dark_mode = true
extract_seed_from_wallpaper = true
scheme_variant = "tonal-spot"
contrast = "standard"`,
  },
  {
    path: '/etc/systemd/system/furrytiesd.service',
    name: 'furrytiesd.service',
    dir: '/etc/systemd/system',
    kind: 'config',
    size: '568 B',
    summary: 'FurrytiesOS system telemetry, hardware & IPC daemon unit',
    content: `[Unit]
Description=FurrytiesOS System Telemetry, Hardware & IPC Daemon
After=systemd-udevd.service NetworkManager.service dbus.service

[Service]
Type=simple
ExecStart=/usr/local/bin/furrytiesd
Restart=on-failure
RestartSec=2s
RuntimeDirectory=furryties

[Install]
WantedBy=multi-user.target`,
  },
];
