import furryLuluPoster from '../assets/images/furryties_03_poster.png';
import defaultVideoPoster from '../assets/images/furryties_default_poster.png';
import furrySakuraFox from '../assets/images/furry_sakura_fox_1796328253062.jpg';
import furryAuroraWolf from '../assets/images/furry_aurora_wolf_1796328253714.jpg';
import furryLanternRedPanda from '../assets/images/furry_lantern_redpanda_1796328255260.jpg';
import furryStarlightLynx from '../assets/images/furry_starlight_lynx_1796328255905.jpg';
import furryRainyCafeCat from '../assets/images/furry_rainy_cafe_cat_1796328256914.jpg';
import defaultWallpaper from '../assets/images/furryties_default_1795959495382.jpg';
import midnightWallpaper from '../assets/images/furryties_01_1795959497198.jpg';
import autumnWallpaper from '../assets/images/furryties_02_1795959498459.jpg';
import type { VirtualFileEntry, WallpaperItem } from '../types/os';

const FURRY_LULU_VIDEO_URL = '/assets/wallpapers/furryties-03.mp4';
const DEFAULT_LIVE_VIDEO_URL = '/assets/wallpapers/default-preview.mp4';

export const BUNDLED_WALLPAPERS: WallpaperItem[] = [
  {
    id: 'furryties-03',
    filename: 'furryties-03.mp4',
    kind: 'video',
    title: 'Furry Lulu Pastel (Live Loop)',
    subtitle: 'Default FurrytiesOS 24s looping pastel furry live video · H.264 1080p',
    systemPath: '/usr/share/backgrounds/furryties/furryties-03.mp4',
    assetUrl: FURRY_LULU_VIDEO_URL,
    posterUrl: furryLuluPoster,
    fallbackSeed: '#E8A2B8',
    accentLabel: 'Lulu Pastel',
    resolution: '1920 × 1080 · 24fps',
  },
  {
    id: 'default',
    filename: 'default.mp4',
    kind: 'video',
    title: 'Abyssal Current (Live Loop)',
    subtitle: 'Looping deep-ocean caustic video wallpaper · 4K H.264 30fps (-stream_loop -1)',
    systemPath: '/usr/share/backgrounds/furryties/default.mp4',
    assetUrl: DEFAULT_LIVE_VIDEO_URL,
    posterUrl: defaultVideoPoster,
    fallbackSeed: '#4FB6E8',
    accentLabel: 'Pelagic Cyan',
    resolution: '3840 × 2160 · 30fps',
  },
  {
    id: 'furry-sakura-fox',
    filename: 'furry-sakura-fox.live',
    kind: 'live-canvas',
    animationPreset: 'sakura',
    title: 'Sakura Shrine Fox',
    subtitle: 'Interactive live furry scene · Drifting cherry blossom petals & twilight bokeh',
    systemPath: '/usr/share/backgrounds/furryties/furry-sakura-fox.live',
    assetUrl: furrySakuraFox,
    fallbackSeed: '#E8A2B8',
    accentLabel: 'Sakura Rose',
    resolution: '60fps · Live Canvas',
  },
  {
    id: 'furry-aurora-wolf',
    filename: 'furry-aurora-wolf.live',
    kind: 'live-canvas',
    animationPreset: 'aurora',
    title: 'Boreal Ridge Wolf',
    subtitle: 'Interactive live furry scene · Shimmering polar aurora ribbons & arctic snow',
    systemPath: '/usr/share/backgrounds/furryties/furry-aurora-wolf.live',
    assetUrl: furryAuroraWolf,
    fallbackSeed: '#45D9B8',
    accentLabel: 'Boreal Emerald',
    resolution: '60fps · Live Canvas',
  },
  {
    id: 'furry-lantern-redpanda',
    filename: 'furry-lantern-redpanda.live',
    kind: 'live-canvas',
    animationPreset: 'fireflies',
    title: 'Lantern Bridge Red Panda',
    subtitle: 'Interactive live furry scene · Glowing autumn fireflies & warm cedar lanterns',
    systemPath: '/usr/share/backgrounds/furryties/furry-lantern-redpanda.live',
    assetUrl: furryLanternRedPanda,
    fallbackSeed: '#F0A44C',
    accentLabel: 'Lantern Amber',
    resolution: '60fps · Live Canvas',
  },
  {
    id: 'furry-starlight-lynx',
    filename: 'furry-starlight-lynx.live',
    kind: 'live-canvas',
    animationPreset: 'cosmos',
    title: 'Observatory Starlight Lynx',
    subtitle: 'Interactive live furry scene · Twinkling starfield, nebula glow & shooting stars',
    systemPath: '/usr/share/backgrounds/furryties/furry-starlight-lynx.live',
    assetUrl: furryStarlightLynx,
    fallbackSeed: '#C792EA',
    accentLabel: 'Nebula Violet',
    resolution: '60fps · Live Canvas',
  },
  {
    id: 'furry-rainy-cafe-cat',
    filename: 'furry-rainy-cafe-cat.live',
    kind: 'live-canvas',
    animationPreset: 'rain',
    title: 'Rainy Conservatory Cat',
    subtitle: 'Interactive live furry scene · Cozy twilight rain streaks & glass water droplets',
    systemPath: '/usr/share/backgrounds/furryties/furry-rainy-cafe-cat.live',
    assetUrl: furryRainyCafeCat,
    fallbackSeed: '#E5A96F',
    accentLabel: 'Twilight Amber',
    resolution: '60fps · Live Canvas',
  },
  {
    id: 'default-static',
    filename: 'default.jpg',
    kind: 'image',
    title: 'Alpine Twilight Overlook',
    subtitle: 'Static fallback hero artwork · Swiss twilight slate & lantern amber',
    systemPath: '/usr/share/backgrounds/furryties/default.jpg',
    assetUrl: defaultWallpaper,
    fallbackSeed: '#6FA3DC',
    accentLabel: 'Alpine Slate',
    resolution: '2752 × 1536',
  },
  {
    id: 'furryties-01',
    filename: 'furryties-01.jpg',
    kind: 'image',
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
    kind: 'image',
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
  { name: 'furryties-ipc', kind: 'Library', role: 'Length-prefixed Unix socket bus & wallpaper playback commands' },
  { name: 'furrytiesd', kind: 'Binary', role: 'Telemetry daemon with VM-safe GPU/thermal fallbacks' },
  { name: 'furryties-ctl', kind: 'Binary', role: 'CLI controller for live/static wallpaper, theme, modes & status' },
  { name: 'furryties-theme', kind: 'Library', role: 'CAM16/HCT Matugen engine with video poster frame extraction' },
  { name: 'furryties-ui', kind: 'Library', role: 'Flexbox layout, spring physics, fontdue & GLES3 shaders' },
  { name: 'furryties-compositor', kind: 'Binary', role: 'Wayland compositor with looping ffmpeg live video wallpaper engine' },
  { name: 'furryties-shell', kind: 'Binary', role: 'Layer-shell top bar, dock, live wallpaper surface & lockscreen' },
  { name: 'furryties-term', kind: 'Binary', role: 'GPU-accelerated PTY terminal with ANSI & splits' },
  { name: 'furryties-files', kind: 'Binary', role: 'Native file manager with git2 status & preview pane' },
  { name: 'furryties-monitor', kind: 'Binary', role: '300-sample ring buffer telemetry & process inspector' },
  { name: 'furryties-setup', kind: 'Binary', role: 'Ratatui GPT/EFI/Btrfs & systemd-boot TUI installer' },
  { name: 'furryties-code', kind: 'Binary', role: 'Liquid Glass rope-buffer editor with LSP support' },
  { name: 'furryties-pkg', kind: 'Binary', role: 'Arch/AUR package manager with Btrfs rollback hooks' },
  { name: 'furryties-settings', kind: 'Binary', role: 'System settings, LIVE video/image wallpaper gallery & shader tuner' },
  { name: 'furryties-ai', kind: 'Binary', role: 'Local Ollama streaming client & IPC action bridge' },
] as const;

export const BOOT_DIAGNOSTICS = [
  {
    id: 'video-wp',
    label: 'Looping Video Live Wallpaper Engine',
    detail: 'Managed ffmpeg RGBA pipe (-stream_loop -1 -re -an) with double-buffered glTexSubImage2D uploads, 720p@24 VM cap, and fullscreen occlusion pause.',
    status: 'Configured',
  },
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
    detail: 'Auto-detects missing /dev/dri/renderD128 or hypervisor in .bash_profile and exports llvmpipe + 1280x720@24fps video decode cap.',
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
    path: '/usr/share/backgrounds/furryties/furryties-03.mp4',
    name: 'furryties-03.mp4',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'video',
    size: '4.9 MiB',
    summary: 'Default FurrytiesOS 24s looping furry pastel live video (Furry Lulu Pastel)',
    wallpaperId: 'furryties-03',
  },
  {
    path: '/usr/share/backgrounds/furryties/default.mp4',
    name: 'default.mp4',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'video',
    size: '9.3 MiB',
    summary: 'Looping deep-ocean caustic live video wallpaper (Abyssal Current)',
    wallpaperId: 'default',
  },
  {
    path: '/usr/share/backgrounds/furryties/furry-sakura-fox.live',
    name: 'furry-sakura-fox.live',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'live-canvas',
    size: 'Live 60fps',
    summary: 'Animated furry live scene — Arctic fox at twilight sakura shrine with falling petals',
    wallpaperId: 'furry-sakura-fox',
  },
  {
    path: '/usr/share/backgrounds/furryties/furry-aurora-wolf.live',
    name: 'furry-aurora-wolf.live',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'live-canvas',
    size: 'Live 60fps',
    summary: 'Animated furry live scene — Silver wolf beneath shimmering boreal aurora & snow',
    wallpaperId: 'furry-aurora-wolf',
  },
  {
    path: '/usr/share/backgrounds/furryties/furry-lantern-redpanda.live',
    name: 'furry-lantern-redpanda.live',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'live-canvas',
    size: 'Live 60fps',
    summary: 'Animated furry live scene — Red panda on mossy lantern bridge with glowing fireflies',
    wallpaperId: 'furry-lantern-redpanda',
  },
  {
    path: '/usr/share/backgrounds/furryties/furry-starlight-lynx.live',
    name: 'furry-starlight-lynx.live',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'live-canvas',
    size: 'Live 60fps',
    summary: 'Animated furry live scene — Pastel lynx observatory with twinkling stars & meteors',
    wallpaperId: 'furry-starlight-lynx',
  },
  {
    path: '/usr/share/backgrounds/furryties/furry-rainy-cafe-cat.live',
    name: 'furry-rainy-cafe-cat.live',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'live-canvas',
    size: 'Live 60fps',
    summary: 'Animated furry live scene — Calico cat in cozy conservatory with twilight rain',
    wallpaperId: 'furry-rainy-cafe-cat',
  },
  {
    path: '/usr/share/backgrounds/furryties/default.jpg',
    name: 'default.jpg',
    dir: '/usr/share/backgrounds/furryties',
    kind: 'image',
    size: '673 KiB',
    summary: 'Static fallback wallpaper (Alpine Twilight Overlook)',
    wallpaperId: 'default-static',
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
    path: '/home/furryties/.config/furryties/theme.toml',
    name: 'theme.toml',
    dir: '/home/furryties/.config/furryties',
    kind: 'config',
    size: '274 B',
    summary: 'Default live video wallpaper & Matugen HCT extraction settings',
    content: `# FurrytiesOS Default Theme & Dynamic Matugen Configuration
wallpaper = "/usr/share/backgrounds/furryties/furryties-03.mp4"
wallpaper_dir = "/usr/share/backgrounds/furryties"
wallpaper_mode = "video"
loop_video = true
video_fps = 24
dark_mode = true
extract_seed_from_wallpaper = true
fit = "fill"`,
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
