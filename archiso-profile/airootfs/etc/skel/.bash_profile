# ~/.bash_profile — FurrytiesOS Installed System Automatic Graphical Session Launcher

[[ -f ~/.bashrc ]] && . ~/.bashrc

# Automatically start the FurrytiesOS Wayland Liquid Glass desktop on tty1
if [[ -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" && "$(tty 2>/dev/null || true)" == "/dev/tty1" ]]; then
    if [[ -r /usr/local/bin/furryties-session-env.sh ]]; then
        # shellcheck source=/dev/null
        source /usr/local/bin/furryties-session-env.sh
    else
        export XDG_RUNTIME_DIR="${XDG_RUNTIME_DIR:-/run/user/$(id -u)}"
        mkdir -p "$XDG_RUNTIME_DIR"
        chmod 700 "$XDG_RUNTIME_DIR"

        # Detect VM / hypervisor or missing 3D render node and enable software GL fallback
        _use_sw_gl=0
        if [[ ! -e /dev/dri/renderD128 ]]; then
            _use_sw_gl=1
        elif grep -qw "nomodeset" /proc/cmdline 2>/dev/null; then
            _use_sw_gl=1
        elif command -v systemd-detect-virt >/dev/null 2>&1 && systemd-detect-virt --quiet; then
            _drm_driver=""
            for _card in /sys/class/drm/card*/device/uevent; do
                if [[ -r "$_card" ]]; then
                    _drm_driver="$(grep -m1 '^DRIVER=' "$_card" 2>/dev/null | cut -d= -f2 || true)"
                    [[ -n "$_drm_driver" ]] && break
                fi
            done
            case "$_drm_driver" in
                virtio_gpu|amdgpu|i915|xe|nouveau|nvidia) ;;
                *) _use_sw_gl=1 ;;
            esac
        fi

        if [[ "$_use_sw_gl" -eq 1 ]]; then
            export WLR_NO_HARDWARE_CURSORS=1
            export LIBGL_ALWAYS_SOFTWARE=1
            export WLR_RENDERER_ALLOW_SOFTWARE=1
            export GALLIUM_DRIVER=llvmpipe
        fi
    fi

    if [[ -x /usr/local/bin/furryties-session ]]; then
        exec /usr/local/bin/furryties-session
    fi
fi
