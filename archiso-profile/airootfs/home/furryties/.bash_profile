# ~/.bash_profile — FurrytiesOS Automatic Graphical Session Launcher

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
            # In VMs (VirtualBox VMSVGA / basic QEMU VGA), check whether a 3D virtio/virgl driver is active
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

    # On Live ISO boot, launch the FurrytiesOS Configuration & Installation Wizard first on tty1.
    # Choosing [Boot Live Desktop Without Installing] inside the wizard exits with code 10 and
    # continues straight into the interactive Liquid Glass desktop session.
    _is_live_iso=0
    if [[ -d /run/archiso ]] || grep -qw 'archisolabel=' /proc/cmdline 2>/dev/null; then
        _is_live_iso=1
    fi

    if [[ "$_is_live_iso" -eq 1 && "${FURRYTIES_SKIP_SETUP:-0}" != "1" && ! -f /tmp/.furryties-skip-setup ]]; then
        if command -v furryties-setup >/dev/null 2>&1; then
            sudo furryties-setup --live-iso
            _setup_rc=$?
            if [[ "$_setup_rc" -eq 10 ]]; then
                touch /tmp/.furryties-skip-setup 2>/dev/null || true
            elif [[ "$_setup_rc" -eq 0 ]]; then
                echo ""
                echo "[furryties] Installation finished. Run 'sudo systemctl reboot' to enter your installed OS,"
                echo "[furryties] or run 'furryties-session' to launch the Live Desktop."
                return 0
            else
                echo ""
                echo "[furryties] Setup exited (code ${_setup_rc})."
                echo "[furryties] Run 'sudo furryties-setup' to retry installation, or 'furryties-session' for the Live Desktop."
                return 0
            fi
        fi
    fi

    if [[ -x /usr/local/bin/furryties-session ]]; then
        exec /usr/local/bin/furryties-session
    fi
fi
