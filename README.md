# Onyx OS

**Onyx OS** is an ultra-lightweight, Arch-based Linux distribution built in Rust featuring a custom Wayland compositor, a Liquid Glass & Matugen HCT UI engine, a hardware/telemetry system daemon, native core applications, and a bootable `archiso` pipeline for UEFI QEMU/KVM testing.

## Architecture

```
+-----------------------------------------------------------------------+
|                         Onyx OS Desktop Stack                         |
+-----------------------------------------------------------------------+
|  onyx-shell (Layer-Shell) | onyx-term | onyx-files | onyx-monitor     |
|  TopBar / Dock / Launcher / Control Center / Notifications / Lock     |
+-----------------------------------------------------------------------+
|            onyx-ui (Flexbox, Springs, Fontdue, Liquid Glass)          |
|            onyx-theme (CAM16 / HCT, Wu Quantizer, Glass Uniforms)     |
+-----------------------------------------------------------------------+
|  onyx-compositor (Wayland, XDG, Layer-Shell, XWayland, BSP Tiling)    |
+-----------------------------------------------------------------------+
|          onyx-ipc (Length-Prefixed Unix Domain Socket Bus)            |
+-----------------------------------------------------------------------+
|  onyxd (CPU/RAM/GPU Telemetry, Profiles, NetworkManager, BlueZ, PW)   |
|  onyx-ctl (CLI) | onyx-setup (Ratatui Btrfs/systemd-boot Installer)   |
+-----------------------------------------------------------------------+
```

## Workspace Crates

| Crate | Kind | Description |
| --- | --- | --- |
| `crates/onyx-ipc` | Library | Versioned Unix socket protocol, framing codec, async client/server |
| `crates/onyxd` | Binary | System daemon for CPU/RAM/GPU telemetry, profiles, D-Bus & PipeWire |
| `crates/onyx-ctl` | Binary | CLI control tool (`status`, `theme`, `mode`, `wallpaper`, `notify`, `workspaces`, `info`) |
| `crates/onyx-theme` | Library | CIE/CAM16/HCT color engine, Wu quantizer, tonal palettes, Liquid Glass uniforms |
| `crates/onyx-ui` | Library | Spring physics, Flexbox layout, reactive widgets, `fontdue` text, GLES3 shaders |
| `crates/onyx-compositor` | Binary | Wayland compositor (DRM/KMS + Winit), BSP/Master-Stack/Floating tiling, glass pass |
| `crates/onyx-shell` | Binary | Desktop shell: wallpaper, top bar, dock, control center, launcher, notifications, lockscreen |
| `crates/onyx-term` | Binary | GPU-accelerated terminal emulator with PTY, VTE/ANSI, splits, tabs, scrollback |
| `crates/onyx-files` | Binary | Native file manager with async FS ops, `git2` status, fuzzy search, preview pane |
| `crates/onyx-monitor` | Binary | Real-time system monitor with 300-sample ring buffers, sparklines, process tree |
| `crates/onyx-setup` | Binary | `ratatui` TUI installer for GPT/EFI/Btrfs subvolumes, `pacstrap`, and `systemd-boot` |

## Default Keybindings (`ch-fr` / Swiss French)

| Shortcut | Action |
| --- | --- |
| `Super + Return` | Launch `onyx-term` |
| `Super + Space` | Toggle application launcher |
| `Super + E` | Launch `onyx-files` |
| `Super + M` | Launch `onyx-monitor` |
| `Super + Q` | Close focused window |
| `Super + F` | Toggle fullscreen |
| `Super + 1..9` | Switch to workspace `1..9` |
| `Super + Shift + 1..9` | Move focused window to workspace `1..9` |
| `Super + L` | Lock session (`ext-session-lock-v1`) |

## `onyx-ctl` CLI Reference

```bash
onyx-ctl status
onyx-ctl theme --seed "#6750A4"
onyx-ctl theme /usr/share/backgrounds/onyx/obsidian.png
onyx-ctl mode gaming          # gaming | dev-ai | silent
onyx-ctl wallpaper /path/to/wallpaper.png
onyx-ctl notify "Build Complete" "All crates compiled cleanly."
onyx-ctl workspaces
onyx-ctl info
```

## Building & Testing

```bash
make check    # cargo check --workspace
make test     # cargo test --workspace
make release  # cargo build --release --workspace
make lint     # clippy + shellcheck
make loc      # per-crate and total lines of code
make iso      # build bootable Arch ISO (requires archiso)
make qemu     # boot ISO in UEFI QEMU/KVM with 40G qcow2 disk
```

## License

All Rights Reserved — Onyx OS. See [LICENSE](LICENSE).