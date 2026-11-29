#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

script_dir=$(cd -- "$(dirname -- "$0")" && pwd)
target=${CARGO_TARGET_DIR:-$(cd -- "$script_dir/../.." && pwd)/target}
kernel=/boot/vmlinuz-6.12.118+deb13-amd64
initramfs="$target/blockrock-os/initramfs.cpio.gz"
output="$target/blockrock-os/blockrock-os.iso"
stage=
image=

finish() {
    local status=$?
    if [[ -n $stage ]]; then rm -rf -- "$stage"; fi
    if [[ -n $image ]]; then rm -f -- "$image"; fi
    if (( status == 0 )); then
        echo 'ESITO: costruzione ISO, 1 passati/0 falliti'
    else
        echo 'ESITO: costruzione ISO, 0 passati/1 falliti'
    fi
}
trap finish EXIT

while (( $# )); do
    case "$1" in
        --help)
            echo "Uso: $0 [--kernel PATH] [--initramfs PATH] [--output PATH]"
            exit 0 ;;
        --kernel|--initramfs|--output)
            if (( $# < 2 )) || [[ -z $2 || $2 == --* ]]; then
                printf 'Manca il percorso per %s\n' "$1" >&2
                exit 2
            fi
            case "$1" in
                --kernel) kernel=$2 ;;
                --initramfs) initramfs=$2 ;;
                --output) output=$2 ;;
            esac
            shift 2 ;;
        *) printf 'Opzione sconosciuta: %s\n' "$1" >&2; exit 2 ;;
    esac
done

for tool in grub-mkrescue xorriso mformat cpio gzip; do
    if ! command -v "$tool" >/dev/null; then
        printf 'Comando richiesto: %s\n' "$tool" >&2
        exit 1
    fi
done
for path in "$kernel" "$initramfs" /usr/lib/grub/i386-pc/modinfo.sh \
    /usr/lib/grub/x86_64-efi/modinfo.sh; do
    if [[ ! -f $path || ! -r $path || ! -s $path ]]; then
        printf 'File richiesto assente, vuoto o non leggibile: %s\n' "$path" >&2
        exit 1
    fi
done

stage=$(mktemp -d /tmp/blockrock-iso.XXXXXXXX)
mkdir -p "$stage/iso/boot/grub" "$stage/overlay"
install -m 644 -- "$kernel" "$stage/iso/boot/vmlinuz"
install -m 644 -- "$initramfs" "$stage/iso/boot/initramfs.cpio.gz"
install -m 644 -- "$script_dir/grub.cfg" "$stage/iso/boot/grub/grub.cfg"
install -m 755 -- "$script_dir/init-iso" "$stage/overlay/init-iso"
(
    cd "$stage/overlay"
    printf 'init-iso\n' | cpio --quiet -o --format=newc --owner=0:0 | gzip -n
) > "$stage/iso/boot/measure.cpio.gz"

mkdir -p -- "$(dirname -- "$output")"
image=$(mktemp "${output}.XXXXXXXX")
# GRUB esamina tutte le tabelle elencate in partmap.lst durante la ricerca EFI.
partmaps='part_acorn part_amiga part_apple part_bsd part_dfly part_dvh part_gpt part_msdos part_plan part_sun part_sunpc'
grub-mkrescue --install-modules="normal configfile linux serial iso9660 fat search $partmaps" \
    --fonts='' --themes='' --locales='' -o "$image" "$stage/iso"
mv -fT -- "$image" "$output"
image=
printf 'ISO: %s (%s byte)\n' "$output" "$(stat -c %s -- "$output")"
