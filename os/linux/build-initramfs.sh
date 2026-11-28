#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$(cd -- "$script_dir/../.." && pwd)/target}
kernel=/boot/vmlinuz-6.12.118+deb13-amd64
release=
output="$target/blockrock-os/initramfs.cpio.gz"
stage=
archive=

finish() {
    local status=$?
    if [[ -n $stage ]]; then
        rm -rf -- "$stage"
    fi
    if [[ -n $archive ]]; then
        rm -f -- "$archive"
    fi
    if (( status == 0 )); then
        echo "ESITO: costruzione initramfs, 1 passati/0 falliti"
    else
        echo "ESITO: costruzione initramfs, 0 passati/1 falliti"
    fi
}
trap finish EXIT

while (( $# )); do
    case "$1" in
        --kernel) kernel=$2 ;;
        --kernel-release) release=$2 ;;
        --initramfs) output=$2 ;;
        *)
            echo "Uso: $0 [--kernel PATH] [--kernel-release RELEASE] [--initramfs PATH]" >&2
            exit 2
            ;;
    esac
    shift 2
done

name=${kernel##*/}
release=${release:-${name#vmlinuz-}}
node="$target/release/node"
for path in "$kernel" "$node" /usr/bin/busybox "/lib/modules/$release/modules.dep"; do
    if [[ ! -r $path ]]; then
        printf 'File richiesto non leggibile: %s\n' "$path" >&2
        exit 1
    fi
done

stage=$(mktemp -d /tmp/blockrock-initramfs.XXXXXXXX)
root="$stage/root"
mkdir -p "$root"/{bin,dev,proc,sys,run,data,modules,tmp}
chmod 1777 "$root/tmp"
install -m 755 -- "$script_dir/init" "$script_dir/udhcpc.sh" "$root/"
install -m 755 -- "$node" "$root/bin/node"
install -m 755 -- /usr/bin/busybox "$root/bin/busybox"
for applet in sh mount umount insmod ip udhcpc cat mkdir stty sync poweroff sleep; do
    ln -s busybox "$root/bin/$applet"
done

copy_libraries() {
    local binary=$1 headers interpreter inventory library
    printf '\nDipendenze di %s\n' "$binary"
    headers=$(readelf -lW -- "$binary")
    interpreter=$(sed -n 's/.*Requesting program interpreter: \(\/[^]]*\)].*/\1/p' <<< "$headers")
    [[ -n $interpreter ]]
    readelf -dW -- "$binary" | awk '/\(NEEDED\)/'
    inventory=$(ldd "$binary")
    printf '%s\n' "$inventory"
    if [[ $inventory == *'not found'* ]]; then
        return 1
    fi
    install -D -- "$interpreter" "$root$interpreter"
    while IFS= read -r library; do
        install -D -- "$library" "$root$library"
    done < <(awk '$2 == "=>" && $3 ~ /^\// {print $3} $1 ~ /^\// {print $1}' <<< "$inventory")
}

copy_libraries "$node"
copy_libraries /usr/bin/busybox

declare -A staged_modules
stage_modules() {
    local list=$1 module deps kind path guest
    shift
    : > "$root/modules/$list"
    for module in "$@"; do
        deps=$(/usr/sbin/modprobe --set-version "$release" --show-depends --ignore-install "$module")
        while read -r kind path _; do
            if [[ $kind == builtin ]]; then
                continue
            fi
            [[ $kind == insmod && $path == /* ]]
            guest="${path%.xz}"
            if [[ ${guest##*/} == crc32c-intel.ko ]]; then
                continue
            fi
            if [[ -n ${staged_modules[$guest]:-} ]]; then
                continue
            fi
            mkdir -p -- "$root${guest%/*}"
            case "$path" in
                *.ko.xz) xz -dc -- "$path" > "$root$guest" ;;
                *.ko) install -m 644 -- "$path" "$root$guest" ;;
                *) printf 'Formato modulo non gestito: %s\n' "$path" >&2; return 1 ;;
            esac
            staged_modules[$guest]=1
            printf '%s\n' "$guest" >> "$root/modules/$list"
            printf 'Modulo %s: %s\n' "$list" "$guest"
        done <<< "$deps"
    done
}

stage_modules network virtio_pci virtio_net
# Il checksum dei metadati ext4 richiede un provider CRC32C. La variante
# generica funziona anche se la CPU emulata è priva di SSE4.2.
stage_modules disk virtio_blk crc32c_generic ext4

mkdir -p -- "$(dirname -- "$output")"
archive=$(mktemp "${output}.XXXXXXXX")
(
    cd "$root"
    find . -print0 | sort -z | cpio --null -o --format=newc --owner=0:0 | gzip -n
) > "$archive"
mv -fT -- "$archive" "$output"
archive=
printf '\nInitramfs: %s (%s byte)\n' "$output" "$(stat -c %s -- "$output")"
