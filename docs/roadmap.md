# Roadmap di BlockRock

Stato aggiornato il 18 dicembre 2026. La visione di riferimento è in
[visione-prodotto.md](visione-prodotto.md).

| Passaggio | Stato | Risultato e criterio di chiusura |
| --- | --- | --- |
| Nodo e rete di prova | Prototipo funzionante | Consenso PoA, sincronizzazione dei blocchi e inoltro delle transazioni anche tramite relay. Provato il 18/12 su due macchine della rete di casa: il seguace recupera la catena in circa 0,2 s e riceve ogni blocco circa 0,1 s dopo il sigillo ([misure](../os/linux/README.md)). Restano peer indicati a mano per reti diverse (oggi solo mDNS), persistenza della coda e preparazione all'esercizio stabile. |
| Conti di prova nella genesi | Corretto | I conti iniziali hanno una chiave esplicita. Il record di metadati impegna allocazioni e set PoA nell’hash del blocco 0. I nuovi conti nascono con una registrazione sigillata in catena. |
| BlockRock OS: immagine Linux | Prototipo verificato | Il nodo parte come unico servizio di un kernel Linux con initramfs: catena in RAM, su disco ext4 con riavvii e in due VM che si sincronizzano via P2P. ISO avviabile BIOS e UEFI, da CD e da disco. Collaudi e misure in [os/linux](../os/linux/README.md). |
| Revisore bare-metal | Prototipo verificato | Programma senza sistema operativo che verifica export BRAU v1, con replay del registro dei conti quando il profilo fidato è BRPF v2. La CI verifica in QEMU sia il corpus v1 sia gli esiti v2 ricavati dal nodo. [Specifica](formato-revisore-v1.md), [revisore](../os/verifier/README.md). |
| Nexus: percorso personale | MVP completato | Passi modificabili e annullabili, interessi, obiettivi personali e di stabilità separati, pausa e ripresa. |
| Nexus: account e dati | MVP completato | Accesso, recupero, cambio password, cancellazione, isolamento fra account, sincronizzazione con controllo delle revisioni, bozze locali ed esportazione/ripristino. |
| Gateway personale | Collegamento e consultazione in sola lettura | Fonte privata assegnata all’account, consenso per categoria e revoca; adattatore per archivi di impegni e date documentate. Ricerca, filtri combinabili e ordinamento delle date, con evidenza di quelle mancanti. Quadro temporaneo, separato dal percorso. Restano da sviluppare altre fonti e analisi delle relazioni. |
| Prisma ispirato all'Ikigai | Storico disponibile | Salvataggio esplicito, note facoltative, consultazione ed eliminazione con annullamento; esportazione e sincronizzazione dell'account. Collegamento ai dati e analisi delle relazioni ancora da definire. |
| Nexus sul PC | Attivato | Servizio utente su loopback, avvio al login, pagina e API controllate nel browser. |
| Accesso privato da altri dispositivi | Preparato; attivazione rimandata | Sincronizzazione verificata con due sessioni browser. L'utente ha scelto di usare per ora il solo PC. Per telefono/altri PC serve l'indirizzo HTTPS del servizio nella rete privata. |
| Backup automatici sul PC | Attivati | Copia SQLite consistente giornaliera, controllo d’integrità e permessi privati. Archivi del gateway e configurazione richiedono copie separate. |
| Backup automatici fuori dal disco del PC | Da configurare | Destinazione separata, pianificazione, conservazione e prova periodica. Il comando di backup consistente e il test di ripristino con account sono già disponibili. |
| Percorso economico con GIANO | Da specificare | Approvare livelli, transizioni e limiti prima delle integrazioni operative. I passi personali non determinano capitale, rischio o ordini. |
| App Android e altre integrazioni | Successivi | Partire dai flussi verificati in Nexus; i moduli IoT, ML e LifeForge richiedono ancora una definizione concreta. |

## Verifica di BlockRock OS e del revisore

Misure del 28–29/11/2026 con QEMU 10.0 e KVM, 1 vCPU per VM.

| Prova | Esito | Misura |
| --- | --- | --- |
| Nodo sull'host | 3/3 | `/health` 200 in 0,05 s |
| VM con catena in RAM (256 MiB) | 3/3 | `/health` 200 in 1,81–1,87 s; initramfs circa 8,8 MB |
| VM con disco ext4, 2 riavvii | 3/3 | punta, saldi, nonce e chiave PoA identici dopo ogni riavvio |
| Due VM in P2P | 3/3 | il seguace recupera 3 blocchi in 2,04–2,16 s; un blocco nuovo arriva in 2,98–3,08 s |
| ISO BIOS/UEFI × CD/disco virtio | 80/80 | primo `/health` 200 con p95 fra 2,27 e 3,67 s; RAM a riposo 48–50 MiB; ISO di 24,7 MiB |
| Revisore BRPF v1: parità con l'oracolo Rust | 41/41 sull’host e in QEMU TCG | 10 casi accettati e 31 respinti |
| Revisore BRPF v1: 30 avvii su 101 blocchi firmati | 30/30 | esito su COM1 in 66,9 ms (p95) dall'avvio di QEMU; ELF di 57.644 byte |

Le misure attuali per il replay BRPF v2 sono nel [README del revisore](../os/verifier/README.md#misure).

L'avvio del revisore deriva da [llm.asm](https://github.com/alesha-pro/llm.asm)
(licenza MIT, crediti nel [README](../README.md#crediti)).

## Verifica Nexus del 7 dicembre 2026

- 30 test sui dati: validazione, migrazione, esportazione, unione, limiti, storico,
  metadati del gateway, ricerca, filtri combinati, intervalli e ordinamento stabile.
- 29 test del servizio: account, storico, sessioni, CSRF, ripristino, concorrenza,
  recupero, Unicode e gateway. Verificati isolamento delle fonti, consenso, revoca
  durante una lettura, errore senza dati obsoleti, limiti, comando SSH,
  configurazione SSH privata dedicata e diagnostica senza dati sensibili.
- 14 scenari browser: percorso personale, due dispositivi, conflitti, bozze offline,
  ripristino, account, mobile, storage pieno, due schede, storico del prisma,
  consenso/revoca del gateway e ricerca/filtri/date con dati sintetici.
- Compilazione TypeScript/Vite e lint dei file modificati riusciti. La CI usa Node 22.

La verifica automatica è inserita anche nel job CI Nexus. Codice Rust e servizi
GIANO non sono stati modificati da questo aggiornamento.

I dettagli di avvio, dati privati e backup sono nella [guida Nexus](../nexus/README.md).
