#!/usr/bin/env bash
set -euo pipefail

ISO_PATH="${1:-out/furryties-os-x86_64.iso}"
DISK_PATH="${FURRYTIES_QEMU_DISK:-furryties-os-disk.qcow2}"
DISK_SIZE="${FURRYTIES_QEMU_DISK_SIZE:-40G}"
RAM_MB="${FURRYTIES_QEMU_RAM:-8192}"
CPUS="${FURRYTIES_QEMU_CPUS:-4}"

find_ovmf_code() {
    local candidates=(
        "/usr/share/edk2/x64/OVMF_CODE.4m.fd"
        "/usr/share/edk2/x64/OVMF_CODE.fd"
        "/usr/share/OVMF/OVMF_CODE_4M.fd"
        "/usr/share/OVMF/OVMF_CODE.fd"
        "/usr/share/qemu/OVMF.fd"
    )
    for path in "${candidates[@]}"; do
        if [[ -f "$path" ]]; then
            printf '%s\n' "$path"
            return 0
        fi
    done
    return 1
}

find_ovmf_vars() {
    local candidates=(
        "/usr/share/edk2/x64/OVMF_VARS.4m.fd"
        "/usr/share/edk2/x64/OVMF_VARS.fd"
        "/usr/share/OVMF/OVMF_VARS_4M.fd"
        "/usr/share/OVMF/OVMF_VARS.fd"
    )
    for path in "${candidates[@]}"; do
        if [[ -f "$path" ]]; then
            printf '%s\n' "$path"
            return 0
        fi
    done
    return 1
}

if ! command -v qemu-system-x86_64 >/dev/null 2>&1; then
    echo "Error: qemu-system-x86_64 is not installed." >&2
    exit 1
fi

if [[ ! -f "$ISO_PATH" ]]; then
    echo "Error: ISO image not found at '$ISO_PATH'. Run 'make iso' first." >&2
    exit 1
fi

if [[ ! -f "$DISK_PATH" ]]; then
    echo "Provisioning ${DISK_SIZE} virtual disk at ${DISK_PATH}..."
    qemu-img create -f qcow2 "$DISK_PATH" "$DISK_SIZE"
fi

OVMF_CODE="$(find_ovmf_code || true)"
OVMF_VARS_SRC="$(find_ovmf_vars || true)"
OVMF_VARS_LOCAL="${FURRYTIES_OVMF_VARS:-./furryties-ovmf-vars.fd}"

QEMU_ARGS=(
    -name "FurrytiesOS"
    -machine "type=q35,accel=kvm"
    -enable-kvm
    -cpu host
    -smp "$CPUS"
    -m "$RAM_MB"
    -device virtio-vga-gl
    -display "gtk,gl=on"
    -device "virtio-net-pci,netdev=net0"
    -netdev "user,id=net0,hostfwd=tcp::2222-:22"
    -device virtio-rng-pci
    -device qemu-xhci
    -device usb-tablet
    -audiodev "pa,id=snd0"
    -device intel-hda
    -device "hda-duplex,audiodev=snd0"
    -drive "file=${DISK_PATH},if=virtio,format=qcow2,cache=writeback"
    -cdrom "$ISO_PATH"
    -boot "order=d"
)

if [[ -n "$OVMF_CODE" ]]; then
    QEMU_ARGS+=(-drive "if=pflash,format=raw,readonly=on,file=${OVMF_CODE}")
    if [[ -n "$OVMF_VARS_SRC" ]]; then
        if [[ ! -f "$OVMF_VARS_LOCAL" ]]; then
            cp "$OVMF_VARS_SRC" "$OVMF_VARS_LOCAL"
        fi
        QEMU_ARGS+=(-drive "if=pflash,format=raw,file=${OVMF_VARS_LOCAL}")
    fi
else
    echo "Warning: OVMF firmware not found; falling back to legacy BIOS boot." >&2
fi

echo "Launching FurrytiesOS in QEMU/KVM..."
exec qemu-system-x86_64 "${QEMU_ARGS[@]}"
