# BlockRock OS su Linux

I collaudi avviano il nodo BlockRock sul sistema host, in una VM QEMU con initramfs o disco dati ext4 e su un link privato tra due VM. Eseguire i comandi dalla radice del repository. Gli script usano `target/` del repository, oppure `$CARGO_TARGET_DIR` se è impostata.

```bash
cargo build --offline --locked --release -p zion-core --bin node
bash os/linux/smoke-host.sh
bash os/linux/build-initramfs.sh
bash os/linux/test-vm.sh direct --accel tcg
bash os/linux/test-reboot.sh --accel tcg
bash os/linux/test-p2p.sh --accel tcg
```

La build dell’immagine usa BusyBox dinamico di sistema, `readelf`, `ldd`, `modprobe`, `xz`, `cpio` e `gzip`. Il kernel predefinito è `/boot/vmlinuz-6.12.118+deb13-amd64`. Per sostituirlo, passare `--kernel PATH` alla build e ai test VM. La build deriva la release dei moduli dal nome `vmlinuz-<release>`. Per un file con un altro nome, passare anche `--kernel-release RELEASE`. L’immagine viene scritta in `$CARGO_TARGET_DIR/blockrock-os/initramfs.cpio.gz`. L’opzione `--initramfs PATH` permette di cambiare il percorso nella build e nei test.

Lo smoke test host usa Python 3, `unshare` e `ip`. Richiede un namespace utente e di rete con la sola loopback, così anche gRPC e P2P rimangono isolati. REST usa una porta libera su `127.0.0.1`. I tre avvii devono rispondere a `/health` e `/blocks` entro 10 secondi e completare l’arresto a SIGTERM.

Le VM usano 1 vCPU, 256 MiB e rete QEMU con `restrict=on`. Il forwarding REST è su una porta libera di `127.0.0.1`. La soglia di avvio è 30 secondi. Con TCG, il test osserva eventuali risposte tardive fino a 90 secondi e conta comunque come falliti gli avvii oltre soglia. Usare `--accel kvm` su un host con `/dev/kvm` accessibile.

Il test di persistenza crea un disco temporaneo da 256 MiB con `/usr/sbin/mkfs.ext4`. Firma con OpenSSL Ed25519 un trasferimento di 7 unità da Alice a Bob, controlla la conferma del blocco e confronta punta, saldi, nonce e chiave pubblica PoA dopo due riavvii. L’init invia SIGTERM al nodo, attende l’uscita, sincronizza il disco e spegne la VM. Tutti i test usano credenziali fittizie, stampano una riga finale `ESITO` e restituiscono un codice diverso da zero in caso di fallimento.

Il test P2P esegue tre prove con un’autorità A e un seguace B. Le seconde NIC virtio condividono un link Ethernet QEMU su un socket TCP in loopback, con IP guest `10.10.0.1/24` e `10.10.0.2/24`. Prima di avviare B, A conferma due trasferimenti firmati dalla stessa Alice. Il test misura il recupero dello storico via `GetChain` entro 30 secondi dall’avvio di B e la replica del terzo trasferimento entro 15 secondi dall’invio REST ad A. Confronta i blocchi, verifica saldi, nonce e unicità delle transazioni e cerca nelle seriali la scoperta mDNS, l’adozione della catena, l’annuncio del nuovo blocco e l’avvio di B come seguace.

Il test P2P compila `os_fixture` con Cargo offline per preparare il seed PoA di A. Gli overlay cpio di prova configurano la stessa genesi su A e B. Solo A riceve il seed PoA. Nei collaudi ext4 e P2P Alice e Bob nascono con le proprie chiavi e saldi 100 e 50, così i blocchi misurati contengono i trasferimenti. Le chiavi private di Alice e Bob restano sull’host e gli overlay contengono la loro allocazione pubblica. Il collaudo tenta anche una registrazione concorrente di Alice e richiede HTTP 409.

## ISO avviabile e benchmark

Dopo la build del nodo e dell’initramfs, costruire l’ISO ibrida BIOS/UEFI con `grub-mkrescue`. Su Debian servono `grub-common`, `grub-pc-bin`, `grub-efi-amd64-bin`, `xorriso` e `mtools`. Per il benchmark servono Python 3, QEMU x86-64 e `ovmf`.

```bash
bash os/linux/build-iso.sh
python3 os/linux/bench-boot.py --runs 1 --accel tcg
python3 os/linux/bench-boot.py --runs 20 --accel kvm
```

L’ISO si trova in `$CARGO_TARGET_DIR/blockrock-os/blockrock-os.iso` oppure in `target/blockrock-os/blockrock-os.iso` con il target predefinito. La build accetta `--kernel PATH`, `--initramfs PATH` e `--output PATH`. Per un’ISO in un percorso diverso, passare `--iso PATH` al benchmark. Il benchmark prova SeaBIOS e OVMF sia da CD-ROM sia dalla stessa ISO collegata come disco raw. Usa `/usr/share/ovmf/OVMF.fd` o, in sua assenza, `/usr/share/OVMF/OVMF_CODE_4M.fd` con `OVMF_VARS_4M.fd` nella stessa directory. Si può indicare il firmware con `--ovmf PATH`.

`--runs` indica il numero di avvii per combinazione. Ogni VM usa 1 vCPU, 256 MiB e forwarding REST in loopback con `restrict=on`. Il benchmark misura dal lancio di QEMU al primo HTTP 200 su `/health`, verifica l’hash della genesi su `/blocks` e legge `MemTotal - MemAvailable` dentro il guest via seriale 30 s dopo il primo HTTP 200. Riporta per combinazione minimo, mediana, p95 con il metodo del rango più vicino e massimo della RAM. Il budget è 32 MiB per l’ISO, 128 MiB per la RAM e, con KVM, 5 s per il p95 di ciascuna combinazione. La riga `ESITO` conta gli avvii e i controlli sui budget.

## Misure del 28/11/2026

Kernel Debian 6.12.118, nodo release, QEMU 10.0 con KVM, 1 vCPU e 256 MiB.

| Prova | Esito | Tempo |
| --- | --- | --- |
| Nodo sull'host | 3/3 | `/health` 200 in 0,05 s |
| VM, catena in RAM | 3/3 | primo `/health` 200 in 1,81–1,87 s dal lancio di QEMU |
| VM, catena in RAM, senza KVM (TCG) | 3/3 | 4,8 s |
| VM, disco ext4, 2 riavvii | 3/3 | 1,91 s; transazione confermata in 4,98 s (tick da 5 s) |
| Due VM, P2P: B recupera 3 blocchi | 3/3 | 2,04–2,16 s dal lancio di B (TCG: 5,5–5,8 s) |
| Due VM, P2P: nuovo blocco da A a B | 3/3 | 2,98–3,08 s dall'invio REST ad A, sigillo incluso (TCG: 4,3–4,6 s) |
| ISO, BIOS da CD (29/11) | 20/20 | primo `/health` 200: mediana 2,92 s, p95 2,97 s; RAM a riposo 50 MiB |
| ISO, BIOS da disco virtio | 20/20 | mediana 2,17 s, p95 2,27 s; 50 MiB |
| ISO, UEFI (OVMF) da CD | 20/20 | mediana 3,32 s, p95 3,67 s; 48 MiB |
| ISO, UEFI (OVMF) da disco virtio | 20/20 | mediana 2,17 s, p95 2,32 s; 48 MiB |

ISO ibrida: 25.944.064 byte (24,7 MiB). La RAM a riposo è `MemTotal - MemAvailable` letta nel guest 30 s dopo il primo `200`. Con un disco IDE emulato (`ide-hd`) al posto di virtio, firmware e GRUB aggiungono circa 3,5 s: UEFI da disco arrivava a 5,7 s. Per questo il banco usa virtio, come le VM reali. L'ISO contiene `init-iso`, un involucro dell'init che risponde solo alla misura della RAM su una terza seriale: va tolto in un'immagine di produzione.

Initramfs: circa 8,8 MB (8,4 MiB), nodo incluso (17,9 MB prima della compressione). A configurazione identica la genesi è riproducibile. A ogni avvio effimero i collaudi ricalcolano l’hash usando la chiave PoA pubblica osservata sul log.

L’immagine parte con una sola autorità locale e zero conti. I saldi delle prove vengono impostati dagli overlay. Un vecchio archivio su disco richiede un nuovo `CHAIN_PATH`.

## Due macchine sulla rete di casa (18/12/2026)

`os/linux/two-hosts.py` prova la rete vera: l'autorità gira su una macchina remota raggiunta via SSH, il seguace su quella locale. Sono due nodi release come processi utente, senza VM, spenti alla fine di ogni giro. L'API REST dell'autorità resta su `127.0.0.1` e si legge con un tunnel SSH. Oggi i nodi si trovano solo con mDNS: le due macchine devono stare nella stessa rete locale.

```bash
cargo build --release --offline --locked -p zion-core --bin node
cargo build --offline --locked -p blockrock-core-lib --example os_fixture
python3 -B os/linux/two-hosts.py --remoto <alias-ssh> --cartella <dir-remota> --uscita <dir-locale>
```

Ogni giro: due blocchi sull'autorità, avvio del seguace, 10 blocchi nuovi seguiti su entrambi i nodi, una transazione inviata al seguace e inoltrata all'autorità, poi confronto di catene e saldi.

Misure del 18/12: autorità su un desktop via cavo, seguace su un portatile in Wi-Fi, stessa rete /24, ping medio 2 ms.

| Prova | Esito | Tempo |
| --- | --- | --- |
| Scoperta mDNS fra le due macchine | 3/3 | in entrambi i sensi, sugli indirizzi della rete di casa |
| Il seguace recupera 3 blocchi | 3/3 | 0,17–0,22 s dal lancio del seguace |
| Nuovo blocco visto dal seguace | 30/30 | 4,97–4,98 s di mediana dall'invio, quasi tutto attesa del tick da 5 s |
| Dal sigillo all'accettazione sul seguace (log, orologi NTP) | 33 blocchi | mediana 106 ms, minimo 61 ms, massimo 193 ms |
| Transazione inviata al seguace e inoltrata | 3/3 | in blocco dopo 4,93–5,06 s |
| Catene e saldi finali uguali, il seguace non sigilla | 3/3 | — |

Per nodi in reti diverse serve un modo per indicare i peer a mano: con il solo mDNS non si trovano.
