# Roadmap di BlockRock

Stato aggiornato il 2 dicembre 2026. La visione di riferimento è in
[visione-prodotto.md](visione-prodotto.md).

| Passaggio | Stato | Risultato e criterio di chiusura |
| --- | --- | --- |
| Nodo e rete di prova | Prototipo funzionante | Consenso PoA, sincronizzazione dei blocchi e inoltro delle transazioni anche tramite relay. Restano separati persistenza della coda e preparazione all'esercizio stabile. |
| Conti di prova nella genesi | Da correggere | La genesi assegna saldi a conti senza chiave (`Alice`, `Bob`, `Charlie`, `Node1`): il primo `POST /accounts` con quel nome lega la chiave e può spendere. La correzione cambia l'hash della genesi e va fatta prima di esporre un nodo in rete. |
| BlockRock OS: immagine Linux | Prototipo verificato | Il nodo parte come unico servizio di un kernel Linux con initramfs: catena in RAM, su disco ext4 con riavvii e in due VM che si sincronizzano via P2P. ISO avviabile BIOS e UEFI, da CD e da disco. Collaudi e misure in [os/linux](../os/linux/README.md). |
| Revisore bare-metal | Prototipo verificato | Programma senza sistema operativo che verifica un export della catena rispetto a un profilo fidato separato ([formato BRAU v1](formato-revisore-v1.md)). La CI lo verifica a ogni push (job «verifier», 39/39 casi in QEMU). Resta il replay completo: firme dei mittenti, nonce e saldi. Dettagli in [os/verifier](../os/verifier/README.md). |
| Nexus: percorso personale | MVP completato | Passi modificabili e annullabili, interessi, obiettivi personali e di stabilità separati, pausa e ripresa. |
| Nexus: account e dati | MVP completato | Accesso, recupero, cambio password, cancellazione, isolamento fra account, sincronizzazione con controllo delle revisioni, bozze locali ed esportazione/ripristino. |
| Gateway personale | Prima anteprima locale | File scelto dalla persona e letto nel browser; collegamento automatico, permessi, analisi del prisma e lettura da Cecchina Hub ancora da realizzare. |
| Prisma ispirato all'Ikigai | Storico disponibile | Salvataggio esplicito, note facoltative, consultazione ed eliminazione con annullamento; esportazione e sincronizzazione dell'account. Collegamento ai dati e analisi delle relazioni ancora da definire. |
| Nexus sul PC | Attivato | Servizio utente su loopback, avvio al login, pagina e API controllate nel browser. |
| Accesso privato da altri dispositivi | Preparato; attivazione rimandata | Sincronizzazione verificata con due sessioni browser. L'utente ha scelto di usare per ora il solo PC. Per telefono/altri PC serve l'indirizzo HTTPS del servizio nella rete privata. |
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
| Revisore: parità con l'oracolo Rust | 39/39 sull'host e in QEMU | 8 casi accettati e 31 respinti |
| Revisore: 30 avvii su 101 blocchi firmati | 30/30 | esito su COM1 in 66,9 ms (p95) dall'avvio di QEMU; ELF di 57.644 byte |

L'avvio del revisore deriva da [llm.asm](https://github.com/alesha-pro/llm.asm)
(licenza MIT, crediti nel [README](../README.md#crediti)).

## Verifica Nexus del 2 dicembre 2026

- 24 test sui dati: validazione, migrazione, esportazione, unione, limiti e storico.
- 17 test del servizio: account, isolamento dello storico, sessioni, CSRF,
  ripristino con letture, scritture concorrenti, recupero e input Unicode.
- 12 scenari browser: percorso personale, due dispositivi, conflitti, bozze offline,
  ripristino, account, mobile, storage pieno, due schede e storico del prisma.
- Compilazione TypeScript/Vite e lint dei file modificati riusciti con Node 22.
- Installazione ripetuta con `npm ci`; audit npm senza vulnerabilità segnalate.

La verifica automatica è inserita anche nel job CI Nexus. Codice Rust e servizi
GIANO non sono stati modificati da questo aggiornamento.

I dettagli di avvio, dati privati e backup sono nella [guida Nexus](../nexus/README.md).
