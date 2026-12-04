#!/usr/bin/env bash
# FurrytiesOS Centralized Wayland / XWayland / VM Session Environment Helper
# Safe to source from .bash_profile, furryties-session, or Hyprland wrappers,
# and safe to execute directly (`scripts/session-env.sh --sync` or `--print`).

_furryties_is_sourced=0
if [[ "${BASH_SOURCE[0]}" != "$0" ]]; then
    _furryties_is_sourced=1
fi

if [[ "$_furryties_is_sourced" -eq 0 ]]; then
    set -euo pipefail
fi

# Detects whether the host is inside a VM without hardware 3D acceleration
# (e.g. VirtualBox VMSVGA without 3D, basic QEMU VGA/bochs, or `nomodeset`).
# Returns 0 when software rendering fallback is needed, 1 on bare-metal / 3D GPU.
furryties_needs_vm_sw_gl() {
    if [[ ! -e /dev/dri/renderD128 ]]; then
        return 0
    fi
    if grep -qw "nomodeset" /proc/cmdline 2>/dev/null; then
        return 0
    fi
    if command -v systemd-detect-virt >/dev/null 2>&1 && systemd-detect-virt --quiet; then
        local drm_driver=""
        local uevent
        for uevent in /sys/class/drm/card*/device/uevent; do
            if [[ -r "$uevent" ]]; then
                drm_driver="$(grep -m1 '^DRIVER=' "$uevent" 2>/dev/null | cut -d= -f2 || true)"
                [[ -n "$drm_driver" ]] && break
            fi
        done
        case "$drm_driver" in
            virtio_gpu|amdgpu|i915|xe|nouveau|nvidia)
                return 1
                ;;
            *)
                return 0
                ;;
        esac
    fi
    return 1
}

# Discovers an active Wayland socket inside XDG_RUNTIME_DIR if WAYLAND_DISPLAY is unset.
furryties_detect_wayland_display() {
    if [[ -n "${WAYLAND_DISPLAY:-}" ]]; then
        printf '%s\n' "$WAYLAND_DISPLAY"
        return 0
    fi
    local runtime_dir="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    local sock
    for sock in "$runtime_dir"/wayland-[0-9]*; do
        if [[ -S "$sock" ]]; then
            basename "$sock"
            return 0
        fi
    done
    return 1
}

# Exports canonical Wayland, toolkit, XKB, and conditional VM fallback variables.
furryties_setup_session_env() {
    export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
    mkdir -p "$XDG_RUNTIME_DIR/furryties"
    chmod 700 "$XDG_RUNTIME_DIR" "$XDG_RUNTIME_DIR/furryties" 2>/dev/null || true

    # Session & portal identity (preserve Hyprland when launched under Hyprland)
    export XDG_SESSION_TYPE="wayland"
    export XDG_CURRENT_DESKTOP="${XDG_CURRENT_DESKTOP:-Hyprland}"
    export XDG_SESSION_DESKTOP="${XDG_SESSION_DESKTOP:-Hyprland}"

    # Wayland-native toolkit flags (Firefox, GTK, Qt, SDL, Electron)
    export MOZ_ENABLE_WAYLAND=1
    export GDK_BACKEND="wayland,x11,*"
    export QT_QPA_PLATFORM="wayland;xcb"
    export QT_WAYLAND_DISABLE_WINDOWDECORATION=1
    export SDL_VIDEODRIVER="wayland"
    export CLUTTER_BACKEND="wayland"
    export ELECTRON_OZONE_PLATFORM_HINT="auto"

    # Swiss-French (ch-fr) default keyboard layout
    export XKB_DEFAULT_LAYOUT="${XKB_DEFAULT_LAYOUT:-ch}"
    export XKB_DEFAULT_VARIANT="${XKB_DEFAULT_VARIANT:-fr}"
    export XKB_DEFAULT_OPTIONS="${XKB_DEFAULT_OPTIONS:-caps:escape}"

    # Preserve or auto-discover active Wayland / XWayland display variables
    local detected_wl=""
    if detected_wl="$(furryties_detect_wayland_display 2>/dev/null)"; then
        export WAYLAND_DISPLAY="$detected_wl"
    fi
    if [[ -z "${DISPLAY:-}" && -S /tmp/.X11-unix/X0 ]]; then
        export DISPLAY=":0"
    fi

    # Ensure D-Bus session bus address is set when systemd user bus exists
    if [[ -z "${DBUS_SESSION_BUS_ADDRESS:-}" && -S "$XDG_RUNTIME_DIR/bus" ]]; then
        export DBUS_SESSION_BUS_ADDRESS="unix:path=$XDG_RUNTIME_DIR/bus"
    fi

    # Conditional VM software-GL fallback — bare-metal GPUs remain completely untouched
    if [[ -z "${LIBGL_ALWAYS_SOFTWARE:-}" ]] && furryties_needs_vm_sw_gl; then
        export WLR_NO_HARDWARE_CURSORS=1
        export WLR_RENDERER_ALLOW_SOFTWARE=1
        export LIBGL_ALWAYS_SOFTWARE=1
        export GALLIUM_DRIVER=llvmpipe
    fi
}

# Synchronizes active graphical session variables into D-Bus and systemd user services
# so portals, Steam, Firefox, and systemd-launched apps never lose WAYLAND_DISPLAY/DISPLAY.
furryties_sync_dbus_systemd_env() {
    local vars=(
        WAYLAND_DISPLAY
        DISPLAY
        XDG_CURRENT_DESKTOP
        XDG_SESSION_TYPE
        XDG_SESSION_DESKTOP
        XDG_RUNTIME_DIR
        MOZ_ENABLE_WAYLAND
        GDK_BACKEND
        QT_QPA_PLATFORM
        SDL_VIDEODRIVER
        ELECTRON_OZONE_PLATFORM_HINT
    )
    if [[ "${LIBGL_ALWAYS_SOFTWARE:-0}" == "1" ]]; then
        vars+=(LIBGL_ALWAYS_SOFTWARE WLR_NO_HARDWARE_CURSORS WLR_RENDERER_ALLOW_SOFTWARE GALLIUM_DRIVER)
    fi

    if command -v dbus-update-activation-environment >/dev/null 2>&1; then
        dbus-update-activation-environment --systemd "${vars[@]}" >/dev/null 2>&1 || true
    fi
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user import-environment "${vars[@]}" >/dev/null 2>&1 || true
    fi
}

furryties_setup_session_env

if [[ "$_furryties_is_sourced" -eq 0 ]]; then
    case "${1:-}" in
        --sync)
            furryties_sync_dbus_systemd_env
            ;;
        --print)
            env | grep -E '^(WAYLAND_DISPLAY|DISPLAY|XDG_|MOZ_|GDK_|QT_|SDL_|ELECTRON_|LIBGL_|WLR_|GALLIUM_|DBUS_)' | sort || true
            ;;
        --exec)
            shift
            furryties_sync_dbus_systemd_env
            exec "$@"
            ;;
        "")
            furryties_sync_dbus_systemd_env
            ;;
        *)
            echo "Usage: $0 [--sync | --print | --exec <cmd...>]" >&2
            exit 2
            ;;
    esac
fi
