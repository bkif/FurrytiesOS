#!/usr/bin/env bash
# shellcheck disable=SC2034
iso_name="furryties-os"
iso_label="FURRYTIES_OS_$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y%m)"
iso_publisher="FurrytiesOS <https://furryties-os.local>"
iso_application="FurrytiesOS Live/Install ISO (Wayland / Liquid Glass)"
iso_version="$(date --date="@${SOURCE_DATE_EPOCH:-$(date +%s)}" +%Y.%m.%d)"
install_dir="furryties"
buildmodes=('iso')
bootmodes=(
    'bios.syslinux'
    'uefi.systemd-boot'
)
arch="x86_64"
pacman_conf="pacman.conf"
airootfs_image_type="squashfs"
airootfs_image_tool_options=('-comp' 'zstd' '-Xcompression-level' '10' '-b' '1M')
bootstrap_tarball_compression=('zstd' '-c' '-T0' '--auto-threads=logical' '--long' '-10')
file_permissions=(
    ["/etc/shadow"]="0:0:400"
    ["/etc/gshadow"]="0:0:400"
    ["/etc/sudoers.d/furryties"]="0:0:440"
    ["/etc/pacman.d/mirrorlist"]="0:0:644"
    ["/root"]="0:0:750"
    ["/etc/skel/.bash_profile"]="0:0:644"
    ["/home/furryties"]="1000:1000:755"
    ["/home/furryties/.bash_profile"]="1000:1000:644"
    ["/home/furryties/.config"]="1000:1000:755"
    ["/home/furryties/.config/furryties"]="1000:1000:755"
    ["/home/furryties/.config/furryties/theme.toml"]="1000:1000:644"
    ["/usr/local/bin/furryties-session"]="0:0:755"
    ["/usr/local/bin/furryties-session-env.sh"]="0:0:755"
    ["/usr/local/bin/furrytiesd"]="0:0:755"
    ["/usr/local/bin/furryties-ctl"]="0:0:755"
    ["/usr/local/bin/furryties-compositor"]="0:0:755"
    ["/usr/local/bin/furryties-shell"]="0:0:755"
    ["/usr/local/bin/furryties-term"]="0:0:755"
    ["/usr/local/bin/furryties-files"]="0:0:755"
    ["/usr/local/bin/furryties-monitor"]="0:0:755"
    ["/usr/local/bin/furryties-setup"]="0:0:755"
    ["/usr/local/bin/furryties-code"]="0:0:755"
    ["/usr/local/bin/furryties-pkg"]="0:0:755"
    ["/usr/local/bin/furryties-settings"]="0:0:755"
    ["/usr/local/bin/furryties-ai"]="0:0:755"
)
