#!/usr/bin/env bash
# shellcheck disable=SC2034
iso_name="onyx-os"
iso_label="ONYX_OS_$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m)"
iso_publisher="Onyx OS <https://onyx-os.local>"
iso_application="Onyx OS Live/Install ISO (Wayland / Liquid Glass)"
iso_version="$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
install_dir="onyx"
buildmodes=('iso')
bootmodes=(
    'bios.syslinux.mbr'
    'bios.syslinux.eltorito'
    'uefi-x64.systemd-boot.esp'
    'uefi-x64.systemd-boot.eltorito'
)
arch="x86_64"
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '15' '-b' '1M')
bootstrap_tarball_compression=('zstd' '-c' '-T0' '--auto-threads=logical' '--long' '-19')
file_permissions=(
    ["/etc/shadow"]="0:0:400"
    ["/etc/gshadow"]="0:0:400"
    ["/root"]="0:0:750"
    ["/usr/local/bin/onyx-session"]="0:0:755"
    ["/usr/local/bin/onyxd"]="0:0:755"
    ["/usr/local/bin/onyx-ctl"]="0:0:755"
    ["/usr/local/bin/onyx-compositor"]="0:0:755"
    ["/usr/local/bin/onyx-shell"]="0:0:755"
    ["/usr/local/bin/onyx-term"]="0:0:755"
    ["/usr/local/bin/onyx-files"]="0:0:755"
    ["/usr/local/bin/onyx-monitor"]="0:0:755"
    ["/usr/local/bin/onyx-setup"]="0:0:755"
    ["/usr/local/bin/onyx-code"]="0:0:755"
    ["/usr/local/bin/onyx-pkg"]="0:0:755"
    ["/usr/local/bin/onyx-settings"]="0:0:755"
    ["/usr/local/bin/onyx-ai"]="0:0:755"
)
