#!/usr/bin/env bash
set -euo pipefail

PROFILE_DIR="${1:-archiso-profile}"
OUT_DIR="${2:-out}"

REQUIRED_BINS=(
    furrytiesd
    furryties-ctl
    furryties-compositor
    furryties-shell
    furryties-term
    furryties-files
    furryties-monitor
    furryties-setup
    furryties-code
    furryties-pkg
    furryties-settings
    furryties-ai
)

fail() {
    echo "[FAIL] $*" >&2
    exit 1
}

pass() {
    echo "[PASS] $*"
}

echo "=== FurrytiesOS ArchISO Profile & Release Verification ==="

[[ -d "$PROFILE_DIR" ]] || fail "Profile directory not found: $PROFILE_DIR"
[[ -f "$PROFILE_DIR/profiledef.sh" ]] || fail "Missing $PROFILE_DIR/profiledef.sh"
[[ -f "$PROFILE_DIR/packages.x86_64" ]] || fail "Missing $PROFILE_DIR/packages.x86_64"
[[ -f "$PROFILE_DIR/pacman.conf" ]] || fail "Missing $PROFILE_DIR/pacman.conf"
[[ -x "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session" ]] || fail "furryties-session missing or not executable"
[[ -x "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session-env.sh" ]] || fail "furryties-session-env.sh missing or not executable"
[[ -f "$PROFILE_DIR/airootfs/usr/share/backgrounds/furryties/default.jpg" ]] || fail "Missing bundled default wallpaper"
[[ -f "$PROFILE_DIR/airootfs/etc/hostname" ]] || fail "Missing /etc/hostname"
[[ -f "$PROFILE_DIR/airootfs/etc/locale.conf" ]] || fail "Missing /etc/locale.conf"
[[ -f "$PROFILE_DIR/airootfs/etc/machine-id" ]] || fail "Missing empty /etc/machine-id"
[[ -f "$PROFILE_DIR/airootfs/etc/systemd/system/getty@tty1.service.d/autologin.conf" ]] || fail "Missing tty1 autologin override"
[[ -f "$PROFILE_DIR/airootfs/home/furryties/.bash_profile" ]] || fail "Missing furryties .bash_profile"
[[ -f "$PROFILE_DIR/airootfs/home/furryties/.config/furryties/theme.toml" ]] || fail "Missing furryties theme.toml"
[[ -f "$PROFILE_DIR/airootfs/etc/skel/.config/hypr/hyprland.conf" ]] || fail "Missing Hyprland hyprland.conf"
[[ -f "$PROFILE_DIR/airootfs/etc/skel/.config/hypr/env.conf" ]] || fail "Missing Hyprland env.conf"
[[ -f "$PROFILE_DIR/airootfs/etc/skel/.config/hypr/liquid-glass.conf" ]] || fail "Missing Hyprland liquid-glass.conf"
[[ -f "$PROFILE_DIR/airootfs/etc/skel/.config/matugen/config.toml" ]] || fail "Missing Matugen config.toml"
grep -qx 'firefox' "$PROFILE_DIR/packages.x86_64" || fail "Missing firefox in packages.x86_64"
grep -qx 'steam' "$PROFILE_DIR/packages.x86_64" || fail "Missing steam in packages.x86_64"
grep -qx 'lib32-mesa' "$PROFILE_DIR/packages.x86_64" || fail "Missing lib32-mesa in packages.x86_64"
grep -qx 'xdg-desktop-portal-hyprland' "$PROFILE_DIR/packages.x86_64" || fail "Missing xdg-desktop-portal-hyprland in packages.x86_64"
grep -qx '\[multilib\]' "$PROFILE_DIR/pacman.conf" || fail "Missing [multilib] in pacman.conf"
pass "Core archiso profile structure, Firefox/Steam/[multilib], Liquid Glass configs, wallpapers, and autologin configs present"

bash -n "$PROFILE_DIR/profiledef.sh"
bash -n "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session"
bash -n "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session-env.sh"
bash -n "$PROFILE_DIR/airootfs/home/furryties/.bash_profile"
bash -n "$PROFILE_DIR/airootfs/etc/skel/.bash_profile"
[[ -f scripts/session-env.sh ]] && bash -n scripts/session-env.sh
pass "Shell syntax verification (bash -n)"

if command -v shellcheck >/dev/null 2>&1; then
    shellcheck "$PROFILE_DIR/profiledef.sh" "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session" "$PROFILE_DIR/airootfs/usr/local/bin/furryties-session-env.sh"
    pass "ShellCheck static analysis clean"
fi

# Verify all 12 release binaries are referenced in profiledef.sh
for bin in "${REQUIRED_BINS[@]}"; do
    grep -q "/usr/local/bin/${bin}" "$PROFILE_DIR/profiledef.sh" || fail "Missing permission entry for ${bin} in profiledef.sh"
done
pass "All ${#REQUIRED_BINS[@]} FurrytiesOS binaries declared in profiledef.sh"

# Check built release binaries if target/release exists
if [[ -d target/release ]]; then
    missing=0
    for bin in "${REQUIRED_BINS[@]}"; do
        if [[ ! -x "target/release/${bin}" ]]; then
            echo "[WARN] Release binary not built yet: target/release/${bin}" >&2
            missing=$((missing + 1))
        fi
    done
    if [[ "$missing" -eq 0 ]]; then
        pass "All ${#REQUIRED_BINS[@]} release binaries built in target/release/"
    fi
fi

# Verify ISO image and SHA256 if already generated
ISO_FILE="${OUT_DIR}/furryties-os-x86_64.iso"
if [[ -f "$ISO_FILE" ]]; then
    size_bytes=$(stat -c '%s' "$ISO_FILE")
    if (( size_bytes < 104857600 )); then
        fail "ISO file looks suspiciously small (${size_bytes} bytes)"
    fi
    sha256sum "$ISO_FILE" > "${ISO_FILE}.sha256"
    pass "ISO image verified (${size_bytes} bytes) and SHA256 written"
else
    echo "[INFO] ISO not built yet (${ISO_FILE}); run 'make iso' on Arch host with mkarchiso."
fi

echo "=== Verification Complete ==="
