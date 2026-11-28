#!/bin/sh
set -eu

case "$1" in
    deconfig)
        ip -4 addr flush dev "$interface"
        ;;
    bound|renew)
        # La rete utente QEMU usa 10.0.2.0/24 per default. Il forwarding REST
        # è sullo stesso segmento, quindi al guest basta la route connessa.
        [ "${subnet:-}" = 255.255.255.0 ]
        ip -4 addr replace "$ip/24" dev "$interface"
        ;;
esac
