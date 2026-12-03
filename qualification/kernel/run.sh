#!/bin/bash
# Compile the pinned PR decision code and exercise it inside a disposable, device-free guest.
set -euo pipefail
version=${1:-$(uname -r)}
kernel=${2:-/boot/vmlinuz-$version}
test -r "$kernel" || { echo "Supply a readable kernel image matching $version" >&2; exit 3; }
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
base=$(dirname "$(realpath "$0")")
root=$work/root
mkdir -p "$root"/{dev,proc,sys,bin,modules}
cd "$work"
source_url=https://raw.githubusercontent.com/gotzl/hid-fanatecff
fetch() { curl --fail --silent --show-error --retry 3 "$source_url/$1/$2" -o "$3"; }
fetch 151ca4cb488568f492238a348c78f9f312b04ee0 hid-ftec.c probe.c.txt
fetch bb9ef18835dd8dbbec8d881520abbe78fd9bdee9 hid-ftec.c ids.c.txt
fetch bb9ef18835dd8dbbec8d881520abbe78fd9bdee9 hid-ftec.h hid-ftec.h
fetch bb9ef18835dd8dbbec8d881520abbe78fd9bdee9 hid-ftecff.c family.c.txt
fetch 10bd3320a777158d5a2ec72a943e8700eb1e7e11 hid-ftecff.c rounding.c.txt
fetch f87a398f052d033fb7f0c1043fc4400c14c0b015 hid-ftec.c gain.c.txt
sed -n '/^static int ftec_client_upload_effect(/,/^}/p' gain.c.txt > gain.inc
# Extract only the transport decisions up to the USB-specific implementation.
sed -n '/^static int ftec_probe(/,/iface = to_usb_interface/p' probe.c.txt |
  sed -n '/if (hdev->group == HID_GROUP_STEAM)/,/iface = to_usb_interface/{ /iface = to_usb_interface/!p; }' > transport.inc
grep -q 'if (!hid_is_usb(hdev))' transport.inc
sed -n '/^static const struct hid_device_id devices\[\] = {/,/^};/p' ids.c.txt > ids.inc
sed -n '/^static u8 ftec_wheel_type_from_pid(/,/^}/p' family.c.txt > family.inc
sed -n '/^static u8 ftecff_scale_resistance_coeff(/,/^}/p' rounding.c.txt > rounding.inc
cp "$base/qualification.c" .
echo 'obj-m := qualification.o' > Kbuild
make -s -C "/lib/modules/$version/build" M="$work" modules
cp qualification.ko "$root/modules/"
cp "$(command -v busybox)" "$root/bin/busybox"
echo '#!/bin/busybox sh' > "$root/init"
cat >> "$root/init" <<'GUEST'
export PATH=/bin
/bin/busybox --install -s /bin
mount -t proc proc /proc
mount -t sysfs sys /sys
mount -t devtmpfs dev /dev
GUEST
while read -r op path rest; do
  [[ "$op" == insmod ]] || continue
  name=$(basename "${path%.zst}"); name=${name%.xz}
  case "$path" in
    *.zst) zstdcat "$path" > "$root/modules/$name";;
    *.xz) xzcat "$path" > "$root/modules/$name";;
    *) cp "$path" "$root/modules/$name";;
  esac
  echo "insmod /modules/$name || poweroff -f" >> "$root/init"
done < <(modprobe --set-version "$version" --show-depends usbhid)
cat >> "$root/init" <<'GUEST'
if insmod /modules/qualification.ko; then echo FTD_GUEST_PASS; fi
poweroff -f
GUEST
chmod +x "$root/init"
(cd "$root" && find . -print0 | cpio --null -o -H newc 2>/dev/null | gzip -1) > initrd.gz
timeout 90 qemu-system-x86_64 -machine accel=kvm:tcg -m 512 -nodefaults -no-reboot -display none -serial stdio \
  -kernel "$kernel" -initrd initrd.gz -append 'console=ttyS0 rdinit=/init panic=-1' > boot.log || { tail -40 boot.log; exit 1; }
grep -q '^FTD_GUEST_PASS' boot.log || { tail -40 boot.log; exit 1; }
grep 'ftd-fixture:' boot.log
