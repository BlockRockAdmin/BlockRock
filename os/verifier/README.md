# Revisore bare-metal di BlockRock

Il guest x86-64 verifica un export BRAU v1 a partire da un profilo fidato
separato. Con BRPF v2 verifica la genesi rispetto alla configurazione e
riproduce il registro dei conti blocco per blocco, incluse firme dei
mittenti, registrazioni, nonce e saldi. Con BRPF v1 verifica framing,
indici, link, hash, sigilli PoA, ID e checkpoint facoltativo.
[Specifica BRAU e BRPF](../../docs/formato-revisore-v1.md)

Il revisore usa Rust `no_std` e lavora su slice senza allocazioni. Il crate
ha un workspace Cargo proprio. L’header Multiboot 1 e la transizione al
long mode derivano da `02-baremetal-os/boot.asm` di Alexey Fateev,
commit `9389c88`, con licenza MIT. [llm.asm](https://github.com/alesha-pro/llm.asm)
[Licenza originale](LICENSE.llm.asm)

Il revisore è distribuito con la licenza AGPL-3.0-only di BlockRock. Il codice derivato da llm.asm conserva la nota di copyright e la licenza MIT originali.

## Build e test

Dalla radice del repository, con NASM, GNU objcopy, grub-file e il target Rust
`x86_64-unknown-none` già installati. Per i test servono anche QEMU x86-64 e
Python 3.

```sh
make -C os/verifier
make -C os/verifier test ACCEL=tcg
cargo test --offline --locked --manifest-path os/verifier/Cargo.toml
```

L’ELF finale è `${CARGO_TARGET_DIR:-target}/blockrock-verifier/verifier.elf`.
Il link è statico a partire da 1 MiB. Make converte l’ELF x86-64
nell’involucro ELF32 stripped per il caricatore Multiboot di QEMU, poi lo
valida con `grub-file --is-x86-multiboot`. Il codice entra in modalità
protetta a 32 bit e passa a long mode. Curve25519 usa il backend scalare.

`make test` verifica sull’host e in QEMU il manifest v1 e il corpus v2
generato dal replay di `blockrock-core`. Verifica anche che ogni VM emetta
una sola riga COM1 e termini entro 5 secondi con il codice atteso.
Per usare KVM, passare `ACCEL=kvm` su una macchina con accesso a `/dev/kvm`.
Il comando `cargo test` diretto esegue il corpus v1. Il test di parità
v2 usa `BLOCKROCK_REPLAY_CORPUS`, impostato da `make test`.

BRPF v2 ammette fino a 8.192 conti, fra genesi e registrazioni.
`account_limit` indica il primo blocco oltre la capacità. Le tabelle
del replay sono in `.bss` e usano 2 MiB.

## Avvio con un export e un profilo

```sh
cargo run --offline --locked -p blockrock-core-lib --example profile_brpf_v2 -- \
  blockrock-core/tests/fixtures/audit/profile-v2.json profile.brpf

qemu-system-x86_64 -machine pc -accel tcg -m 64M -smp 1 \
  -nodefaults -display none -monitor none -serial stdio -nic none -no-reboot \
  -device isa-debug-exit,iobase=0xf4,iosize=4 \
  -kernel "${CARGO_TARGET_DIR:-target}/blockrock-verifier/verifier.elf" \
  -initrd "chain.brau,profile.brpf"
```

Il primo modulo contiene l’export e il secondo il profilo fidato, da
ottenere da una fonte indipendente. Per convertire un profilo v1 usare
l’esempio `profile_brpf`. La riga seriale ha la forma seguente.

```text
BRAU_RESULT <outcome> <block_index|-> blocks=<n> tsc=<ticks>
```

`blocks` conta i record verificati con successo, compresa la genesi.
`tsc` è il delta del contatore del guest intorno al solo audit BRAU, dopo il
caricamento del profilo. Con `isa-debug-exit`, QEMU termina con codice 33 per
`ok` e 35 per gli errori. In assenza del dispositivo il guest tenta lo
spegnimento ACPI della macchina QEMU `pc`.

## Misure

```sh
make -C os/verifier bench ACCEL=tcg RUNS=30
make -C os/verifier bench ACCEL=kvm RUNS=30
```

L’esempio host genera la genesi e 100 blocchi PoA firmati, ciascuno con un
trasferimento firmato da Alice a Bob, e un profilo BRPF v2 con checkpoint
della punta. Il runner misura il tempo host dal lancio di QEMU alla ricezione del
primo fine riga seriale con un orologio monotono. Stampa i singoli campioni,
il p95 per rango e il delta TSC. Riporta separatamente le dimensioni dell’ELF,
dei due moduli e la somma di `p_memsz` dei segmenti `PT_LOAD`.

Misure del 04/12/2026 su QEMU 10.0.13 con TCG, un i9-13900H, 1 vCPU e
64 MiB di RAM guest. Tutti e cinque gli avvii accettano i 101 blocchi
(40.899 byte BRAU, 209 byte BRPF v2).

| Misura | Mediana | p95 |
| --- | ---: | ---: |
| Da lancio QEMU a riga COM1 | 272,141 ms | 286,747 ms |
| Delta TSC del replay | 436.384.796 | 485.112.732 |

Con KVM, stesso host e stessi moduli, 30 avvii su 30 accettano i 101 blocchi.
Parità con l'oracolo del nodo: 41/41 con BRPF v1 e 30/30 con BRPF v2, sull'host e in QEMU.

| Misura (KVM) | Mediana | p95 |
| --- | ---: | ---: |
| Da lancio QEMU a riga COM1 | 94,729 ms | 107,771 ms |
| Delta TSC del replay | 78.364.059 | 88.181.814 |

L’ELF stripped occupa 65.836 byte, 8.192 in più della versione precedente
(+14,2%). I due segmenti `PT_LOAD` occupano 59.524 byte (RX) e 2.191.360
byte (RW) in memoria, per un totale di 2.250.884 byte (2,15 MiB).
