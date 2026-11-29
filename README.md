# FurrytiesOS

**FurrytiesOS** is an ultra-lightweight, Arch-based Linux distribution built in Rust featuring a custom Wayland compositor, a Liquid Glass & Matugen HCT UI engine, a hardware/telemetry system daemon, native core applications, and a bootable `archiso` pipeline for UEFI QEMU/KVM testing.

## Architecture

```
+-----------------------------------------------------------------------+
|                         FurrytiesOS Desktop Stack                         |
+-----------------------------------------------------------------------+
|  furryties-shell (Layer-Shell) | furryties-term | furryties-files | furryties-monitor     |
|  TopBar / Dock / Launcher / Control Center / Notifications / Lock     |
+-----------------------------------------------------------------------+
|            furryties-ui (Flexbox, Springs, Fontdue, Liquid Glass)          |
|            furryties-theme (CAM16 / HCT, Wu Quantizer, Glass Uniforms)     |
+-----------------------------------------------------------------------+
|  furryties-compositor (Wayland, XDG, Layer-Shell, XWayland, BSP Tiling)    |
+-----------------------------------------------------------------------+
|          furryties-ipc (Length-Prefixed Unix Domain Socket Bus)            |
+-----------------------------------------------------------------------+
|  furrytiesd (CPU/RAM/GPU Telemetry, Profiles, NetworkManager, BlueZ, PW)   |
|  furryties-ctl (CLI) | furryties-setup (Ratatui Btrfs/systemd-boot Installer)   |
+-----------------------------------------------------------------------+
```

## Workspace Crates

| Crate | Kind | Description |
| --- | --- | --- |
| `crates/furryties-ipc` | Library | Versioned Unix socket protocol, framing codec, async client/server |
| `crates/furrytiesd` | Binary | System daemon for CPU/RAM/GPU telemetry, profiles, D-Bus & PipeWire |
| `crates/furryties-ctl` | Binary | CLI control tool (`status`, `theme`, `mode`, `wallpaper`, `notify`, `workspaces`, `info`) |
| `crates/furryties-theme` | Library | CIE/CAM16/HCT color engine, Wu quantizer, tonal palettes, Liquid Glass uniforms |
| `crates/furryties-ui` | Library | Spring physics, Flexbox layout, reactive widgets, `fontdue` text, GLES3 shaders |
| `crates/furryties-compositor` | Binary | Wayland compositor (DRM/KMS + Winit), BSP/Master-Stack/Floating tiling, glass pass |
| `crates/furryties-shell` | Binary | Desktop shell: wallpaper, top bar, dock, control center, launcher, notifications, lockscreen |
| `crates/furryties-term` | Binary | GPU-accelerated terminal emulator with PTY, VTE/ANSI, splits, tabs, scrollback |
| `crates/furryties-files` | Binary | Native file manager with async FS ops, `git2` status, fuzzy search, preview pane |
| `crates/furryties-monitor` | Binary | Real-time system monitor with 300-sample ring buffers, sparklines, process tree |
| `crates/furryties-setup` | Binary | `ratatui` TUI installer for GPT/EFI/Btrfs subvolumes, `pacstrap`, and `systemd-boot` |
| `crates/furryties-code` | Binary | Native Liquid Glass code editor with Rope buffer, syntax highlighter, and LSP client |
| `crates/furryties-pkg` | Binary | Native Arch/AUR package manager with `vercmp`, dependency DAG resolver, and Btrfs rollbacks |
| `crates/furryties-settings` | Binary | Liquid Glass system settings app & live Matugen/shader tuner |
| `crates/furryties-ai` | Binary | Local Ollama streaming assistant with RAG context and allowlisted `furryties-ipc` action dispatcher |

## Default Keybindings (`ch-fr` / Swiss French)

| Shortcut | Action |
| --- | --- |
| `Super + Return` | Launch `furryties-term` |
| `Super + Space` | Toggle application launcher |
| `Super + E` | Launch `furryties-files` |
| `Super + M` | Launch `furryties-monitor` |
| `Super + Q` | Close focused window |
| `Super + F` | Toggle fullscreen |
| `Super + 1..9` | Switch to workspace `1..9` |
| `Super + Shift + 1..9` | Move focused window to workspace `1..9` |
| `Super + L` | Lock session (`ext-session-lock-v1`) |

## `furryties-ctl` CLI Reference

```bash
furryties-ctl status
furryties-ctl theme --seed "#6750A4"
furryties-ctl theme /usr/share/backgrounds/furryties/obsidian.png
furryties-ctl mode gaming          # gaming | dev-ai | silent
furryties-ctl wallpaper /path/to/wallpaper.png
furryties-ctl notify "Build Complete" "All crates compiled cleanly."
furryties-ctl workspaces
furryties-ctl info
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

## Automated ISO Builds & GitHub Releases

Every push to `main` touching `crates/**`, `archiso-profile/**`, `Cargo.toml`, `Cargo.lock`, or `.github/workflows/build-iso.yml`—as well as any manual trigger—runs the **Build and Release FurrytiesOS ISO** GitHub Actions workflow inside an `archlinux:latest` container:

1. **Trigger manually:** Open the repository's **Actions** tab on GitHub, select **Build and Release FurrytiesOS ISO**, and click **Run workflow**.
2. **Download the ISO:** Open the **Releases** page and download the `furryties-os-YYYY.MM.DD-x86_64.iso` image and its matching `.sha256` checksum from the rolling **`latest-iso`** release (`FurrytiesOS Latest ISO`).
3. **Verify and boot in QEMU/KVM:**
   ```bash
   sha256sum -c furryties-os-*.iso.sha256
   ./scripts/run-qemu.sh furryties-os-*.iso
   ```

## License

All Rights Reserved — FurrytiesOS. See [LICENSE](LICENSE).