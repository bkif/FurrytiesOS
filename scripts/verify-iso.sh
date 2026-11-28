#!/usr/bin/env bash
set -euo pipefail

PROFILE_DIR="${1:-archiso-profile}"
OUT_DIR="${2:-out}"

REQUIRED_BINS=(
    onyxd
    onyx-ctl
    onyx-compositor
    onyx-shell
    onyx-term
    onyx-files
    onyx-monitor
    onyx-setup
    onyx-code
    onyx-pkg
    onyx-settings
    onyx-ai
)

fail() {
    echo "[FAIL] $*" >&2
    exit 1
}

pass() {
    echo "[PASS] $*"
}

echo "=== Onyx OS ArchISO Profile & Release Verification ==="

[[ -d "$PROFILE_DIR" ]] || fail "Profile directory not found: $PROFILE_DIR"
[[ -f "$PROFILE_DIR/profiledef.sh" ]] || fail "Missing $PROFILE_DIR/profiledef.sh"
[[ -f "$PROFILE_DIR/packages.x86_64" ]] || fail "Missing $PROFILE_DIR/packages.x86_64"
[[ -f "$PROFILE_DIR/pacman.conf" ]] || fail "Missing $PROFILE_DIR/pacman.conf"
[[ -x "$PROFILE_DIR/airootfs/usr/local/bin/onyx-session" ]] || fail "onyx-session missing or not executable"
pass "Core archiso profile structure present"

bash -n "$PROFILE_DIR/profiledef.sh"
bash -n "$PROFILE_DIR/airootfs/usr/local/bin/onyx-session"
pass "Shell syntax verification (bash -n)"

if command -v shellcheck >/dev/null 2>&1; then
    shellcheck "$PROFILE_DIR/profiledef.sh" "$PROFILE_DIR/airootfs/usr/local/bin/onyx-session"
    pass "ShellCheck static analysis clean"
fi

# Verify all 12 release binaries are referenced in profiledef.sh
for bin in "${REQUIRED_BINS[@]}"; do
    grep -q "/usr/local/bin/${bin}" "$PROFILE_DIR/profiledef.sh" || fail "Missing permission entry for ${bin} in profiledef.sh"
done
pass "All ${#REQUIRED_BINS[@]} Onyx OS binaries declared in profiledef.sh"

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
ISO_FILE="${OUT_DIR}/onyx-os-x86_64.iso"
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
