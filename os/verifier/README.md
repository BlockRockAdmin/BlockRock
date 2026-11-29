# Revisore bare-metal di BlockRock

Il guest x86-64 verifica un export BRAU v1 partendo dalla genesi e dalle
chiavi PoA di un profilo fidato separato. Controlla framing, indici, link,
hash, sigilli PoA, ID delle transazioni e checkpoint facoltativo. Il replay
contabile resta una funzione del nodo. [Contratto BRAU e BRPF v1](../../docs/formato-revisore-v1.md)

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

`make test` confronta esito e indice con tutti i casi del manifest, prima
sull’host e poi in QEMU. Verifica inoltre che ogni VM emetta una sola riga
COM1 e termini entro 5 secondi con il codice atteso. Per usare KVM, passare
`ACCEL=kvm` su una macchina con accesso a `/dev/kvm`.

## Avvio con un export e un profilo

```sh
cargo run --offline --locked -p blockrock-core-lib --example profile_brpf -- \
  profile.json profile.brpf

qemu-system-x86_64 -machine pc -accel tcg -m 64M -smp 1 \
  -nodefaults -display none -monitor none -serial stdio -nic none -no-reboot \
  -device isa-debug-exit,iobase=0xf4,iosize=4 \
  -kernel "${CARGO_TARGET_DIR:-target}/blockrock-verifier/verifier.elf" \
  -initrd "chain.brau,profile.brpf"
```

Il primo modulo contiene l’export e il secondo il profilo fidato, da
ottenere da una fonte indipendente. La riga seriale ha la forma seguente.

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
trasferimento firmato da Alice a Bob, e un profilo con checkpoint della
punta. Il runner misura il tempo host dal lancio di QEMU alla ricezione del
primo fine riga seriale con un orologio monotono. Stampa i singoli campioni,
il p95 per rango e il delta TSC. Riporta separatamente le dimensioni dell’ELF,
dei due moduli e la somma di `p_memsz` dei segmenti `PT_LOAD`.

Misure del 29/11/2026, QEMU 10.0, 1 vCPU, 64 MiB, catena di 101 blocchi (genesi + 100):

| Prova | Esito | Riga seriale dal lancio di QEMU |
| --- | --- | --- |
| Parità sull'host | 39/39 | — |
| Parità in QEMU con KVM | 39/39 | 40–60 ms per caso |
| 30 avvii con KVM | 30/30 `ok`, 101 blocchi | mediana 57,8 ms, p95 66,9 ms |

ELF stripped: 57.644 byte. La sola verifica dei 101 blocchi richiede circa
20 milioni di cicli TSC (mediana), meno di 10 ms su un i9-13900H.
