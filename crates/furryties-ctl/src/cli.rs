//! Complete `clap` CLI grammar for `furryties-ctl`.

use clap::{Parser, Subcommand, ValueEnum};
use furryties_ipc::types::PerformanceProfile;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ShellKind {
    Bash,
    Zsh,
    Fish,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum NotifyUrgencyArg {
    Low,
    Normal,
    Critical,
}

#[derive(Debug, Parser)]
#[command(
    name = "furryties-ctl",
    version,
    about = "FurrytiesOS system, compositor, theme, hardware, package, and AI control CLI"
)]
pub struct Cli {
    /// Override the furrytiesd Unix domain socket path.
    #[arg(long, global = true)]
    pub socket: Option<PathBuf>,

    /// Emit JSON output instead of formatted Unicode tables.
    #[arg(long, global = true)]
    pub json: bool,

    /// Emit compact single-line JSON (implies `--json`).
    #[arg(long, global = true)]
    pub compact: bool,

    /// Disable ANSI color escape sequences.
    #[arg(long, global = true)]
    pub no_color: bool,

    /// RPC request timeout in milliseconds.
    #[arg(long, global = true, default_value_t = 4000)]
    pub timeout_ms: u64,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Display live hardware telemetry, audio, network, theme, and active profile.
    Status {
        /// Include extended thermal, disk, and battery queries.
        #[arg(long)]
        detailed: bool,
        /// Stream live status snapshots repeatedly until interrupted (or `--count` reached).
        #[arg(long)]
        watch: bool,
        /// Polling interval in milliseconds when `--watch` is enabled.
        #[arg(long, default_value_t = 1000)]
        interval_ms: u64,
        /// Optional maximum number of frames in `--watch` mode (unlimited when omitted).
        #[arg(long)]
        count: Option<usize>,
    },
    /// Extract or apply a Matugen HCT Material You theme from wallpaper image/video or hex seed.
    Theme {
        /// Path to a wallpaper image or video (MP4/WebM/MKV/MOV/GIF/PNG/JPEG/WebP).
        wallpaper: Option<PathBuf>,
        /// Explicit hex seed color (e.g. #6750A4).
        #[arg(long)]
        seed: Option<String>,
        /// Generate a Light mode palette instead of Dark mode.
        #[arg(long)]
        light: bool,
        /// Show ANSI truecolor token swatches.
        #[arg(long)]
        swatches: bool,
    },
    /// Tune live Liquid Glass compositor shader uniforms.
    Glass {
        #[arg(long)]
        blur_radius: Option<f32>,
        #[arg(long)]
        refraction_ior: Option<f32>,
        #[arg(long)]
        chromatic_offset: Option<f32>,
        #[arg(long)]
        tint_alpha: Option<f32>,
        #[arg(long)]
        corner_radius: Option<f32>,
        #[arg(long)]
        rim_intensity: Option<f32>,
        #[arg(long)]
        noise_grain: Option<f32>,
    },
    /// Switch active system performance profile (gaming | dev-ai | silent).
    Mode {
        profile: PerformanceProfile,
    },
    /// Set static/video desktop wallpaper or control live video wallpaper playback.
    #[command(args_conflicts_with_subcommands = true)]
    Wallpaper {
        /// Direct path to a wallpaper image or video (shorthand for `wallpaper set <path>`).
        path: Option<PathBuf>,
        #[command(subcommand)]
        action: Option<WallpaperCommand>,
    },
    /// Control PipeWire audio sink/source volume and mute state.
    Audio {
        #[command(subcommand)]
        action: AudioCommand,
    },
    /// Control display backlight brightness (0..100%).
    Brightness {
        /// Percentage in 0..=100.
        percent: f32,
    },
    /// Manage Wi-Fi and network state via NetworkManager / furrytiesd.
    Network {
        #[command(subcommand)]
        action: NetworkCommand,
    },
    /// Manage Bluetooth adapter power and device connections.
    Bluetooth {
        #[command(subcommand)]
        action: BluetoothCommand,
    },
    /// Send a desktop notification to furryties-shell.
    Notify {
        title: String,
        body: String,
        #[arg(long, default_value = "normal")]
        urgency: NotifyUrgencyArg,
        #[arg(long, default_value_t = 5000)]
        timeout_ms: u32,
    },
    /// Inspect or dispatch Wayland compositor workspaces and window commands.
    Workspaces {
        #[command(subcommand)]
        action: Option<WorkspaceCommand>,
    },
    /// List connected Wayland display outputs or update fractional scaling.
    Outputs {
        /// Optional output name (e.g. DP-1) to update scale.
        #[arg(long)]
        set_scale: Option<String>,
        /// Scale factor in 0.5..=4.0 (e.g. 1.25).
        #[arg(long)]
        scale: Option<f32>,
    },
    /// Configure XKB keyboard layout (defaults to Swiss French ch(fr)).
    Keymap {
        #[arg(long, default_value = "ch")]
        layout: String,
        #[arg(long, default_value = "fr")]
        variant: String,
        #[arg(long, default_value = "pc105")]
        model: String,
        #[arg(long, default_value_t = 35)]
        repeat_rate: u16,
        #[arg(long, default_value_t = 250)]
        repeat_delay_ms: u16,
    },
    /// Query or dry-run package transactions via `furryties-pkg` IPC bridge.
    Pkg {
        #[command(subcommand)]
        action: PkgCommand,
    },
    /// Read or patch persistent system settings via `furryties-settings` IPC bridge.
    Settings {
        #[command(subcommand)]
        action: SettingsCommand,
    },
    /// Interact with local `furryties-ai` / Ollama assistant over IPC.
    Ai {
        #[command(subcommand)]
        action: AiCommand,
    },
    /// Print FurrytiesOS host, kernel, compositor, and IPC summary.
    Info,
    /// Run local health & environment diagnostics (socket, Wayland, GPU, PipeWire, keymap).
    Doctor,
    /// Generate shell completion scripts for bash, zsh, or fish.
    Completions {
        shell: ShellKind,
    },
}

#[derive(Debug, Subcommand)]
pub enum WallpaperCommand {
    /// Set desktop wallpaper (video .mp4/.webm/.mkv/.mov/.gif or image .png/.jpg/.webp).
    Set { path: PathBuf },
    /// Pause looping video wallpaper decoding.
    Pause,
    /// Resume looping video wallpaper decoding.
    Resume,
}

#[derive(Debug, Subcommand)]
pub enum AudioCommand {
    /// Set volume percentage (0..=150) on default sink or source.
    Set {
        percent: f32,
        #[arg(long)]
        source: bool,
        #[arg(long)]
        muted: bool,
    },
    /// Mute default audio sink (or `--source`).
    Mute {
        #[arg(long)]
        source: bool,
    },
    /// Unmute default audio sink (or `--source`).
    Unmute {
        #[arg(long)]
        source: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum NetworkCommand {
    /// Trigger an active Wi-Fi scan.
    Scan,
    /// Connect to a Wi-Fi SSID.
    Connect {
        ssid: String,
        #[arg(long)]
        password: Option<String>,
    },
    /// Disconnect active Wi-Fi session.
    Disconnect,
}

#[derive(Debug, Subcommand)]
pub enum BluetoothCommand {
    /// Power Bluetooth adapter on or off.
    Power {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Connect to a paired Bluetooth MAC address.
    Connect { address: String },
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    /// List all workspaces and active windows.
    List,
    /// Switch active workspace to `id` (1..=9).
    Switch { id: u8 },
    /// Move focused window to workspace `id`.
    MoveTo { id: u8 },
    /// Cycle tiling layout (BSP -> Master-Stack -> Monocle).
    CycleLayout,
    /// Toggle fullscreen on focused window.
    Fullscreen,
    /// Toggle floating mode on focused window.
    Float,
    /// Toggle desktop overview mode.
    Overview,
    /// Lock the active Wayland session.
    Lock,
}

#[derive(Debug, Subcommand)]
pub enum PkgCommand {
    /// Search local & sync packages.
    Query {
        pattern: String,
        #[arg(long)]
        installed: bool,
        #[arg(long)]
        updates: bool,
        #[arg(long)]
        aur: bool,
        #[arg(long, default_value_t = 30)]
        limit: usize,
    },
    /// Plan an install or removal transaction (with optional Btrfs snapshot).
    Plan {
        packages: Vec<String>,
        #[arg(long)]
        remove: bool,
        #[arg(long, default_value_t = true)]
        snapshot: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// Fetch active settings snapshot.
    Get,
    /// Set a key within a named section (`section key value`).
    Set {
        section: String,
        key: String,
        value: String,
        #[arg(long, default_value_t = true)]
        persist: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum AiCommand {
    /// List locally installed Ollama models.
    Models,
    /// Dispatch a prompt to `furryties-ai`.
    Ask {
        prompt: String,
        #[arg(long, default_value = "llama3.2")]
        model: String,
        #[arg(long, default_value_t = true)]
        tools: bool,
    },
}
