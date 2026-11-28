# BlockRock OS su Linux

I primi tre passi avviano il nodo BlockRock sul sistema host, in una VM QEMU con initramfs e con un disco dati ext4 persistente. Eseguire i comandi dalla radice del repository. Gli script usano `target/` del repository, oppure `$CARGO_TARGET_DIR` se è impostata.

```bash
cargo build --locked --release -p zion-core --bin node
bash os/linux/smoke-host.sh
bash os/linux/build-initramfs.sh
bash os/linux/test-vm.sh direct --accel tcg
bash os/linux/test-reboot.sh --accel tcg
```

La build dell’immagine usa BusyBox dinamico di sistema, `readelf`, `ldd`, `modprobe`, `xz`, `cpio` e `gzip`. Il kernel predefinito è `/boot/vmlinuz-6.12.118+deb13-amd64`. Per sostituirlo, passare `--kernel PATH` alla build e ai test VM. La build deriva la release dei moduli dal nome `vmlinuz-<release>`. Per un file con un altro nome, passare anche `--kernel-release RELEASE`. L’immagine viene scritta in `$CARGO_TARGET_DIR/blockrock-os/initramfs.cpio.gz`. L’opzione `--initramfs PATH` permette di cambiare il percorso nella build e nei test.

Lo smoke test host usa Python 3, `unshare` e `ip`. Richiede un namespace utente e di rete con la sola loopback, così anche gRPC e P2P rimangono isolati. REST usa una porta libera su `127.0.0.1`. I tre avvii devono rispondere a `/health` e `/blocks` entro 10 secondi e completare l’arresto a SIGTERM.

Le VM usano 1 vCPU, 256 MiB e rete QEMU con `restrict=on`. Il forwarding REST è su una porta libera di `127.0.0.1`. La soglia di avvio è 30 secondi. Con TCG, il test osserva eventuali risposte tardive fino a 90 secondi e conta comunque come falliti gli avvii oltre soglia. Usare `--accel kvm` su un host con `/dev/kvm` accessibile.

Il test di persistenza crea un disco temporaneo da 256 MiB con `/usr/sbin/mkfs.ext4`. Firma con OpenSSL Ed25519 un trasferimento di 7 unità da Alice a Bob, controlla la conferma del blocco e confronta punta, saldi, nonce e chiave pubblica PoA dopo due riavvii. L’init invia SIGTERM al nodo, attende l’uscita, sincronizza il disco e spegne la VM. Tutti i test usano credenziali fittizie, stampano una riga finale `ESITO` e restituiscono un codice diverso da zero in caso di fallimento.

## Misure del 28/11/2026

Kernel Debian 6.12.118, nodo release, QEMU 10.0 con KVM, 1 vCPU e 256 MiB.

| Prova | Esito | Tempo |
| --- | --- | --- |
| Nodo sull'host | 3/3 | `/health` 200 in 0,05 s |
| VM, catena in RAM | 3/3 | primo `/health` 200 in 1,81–1,87 s dal lancio di QEMU |
| VM, catena in RAM, senza KVM (TCG) | 3/3 | 4,8 s |
| VM, disco ext4, 2 riavvii | 3/3 | 1,91 s; transazione confermata in 4,98 s (tick da 5 s) |

Initramfs: circa 8,8 MB (8,4 MiB), nodo incluso (17,9 MB prima della compressione). La genesi è deterministica: stesso hash sull'host e nelle VM.

**Limite noto del nodo, non di questa immagine.** La genesi assegna saldi a conti di prova senza chiave (`Alice`, `Bob`, `Charlie`, `Node1`). Il primo `POST /accounts` con quel nome lega la chiave e può spendere il saldo. Va bene per i collaudi, non per un nodo esposto in rete.
