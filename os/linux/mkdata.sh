#!/usr/bin/env bash
set -euo pipefail

created=
finish() {
    local status=$?
    if (( status == 0 )); then
        echo "ESITO: disco ext4, 1 passati/0 falliti"
    else
        if [[ -n $created ]]; then
            rm -f -- "$created"
        fi
        echo "ESITO: disco ext4, 0 passati/1 falliti"
    fi
}
trap finish EXIT

if (( $# != 1 )); then
    echo "Uso: $0 PERCORSO_DISCO.raw" >&2
    exit 2
fi

image=$(realpath -m -- "$1")
(set -o noclobber; : > "$image")
created=$image
truncate -s 256M -- "$image"
/usr/sbin/mkfs.ext4 -q -F "$image"
printf 'Disco ext4: %s (%s byte)\n' "$image" "$(stat -c %s -- "$image")"
