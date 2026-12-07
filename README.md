<p align="center">
  <img src="docs/assets/blockrock-banner.svg" alt="BlockRock — ogni scelta lascia una traccia, ogni percorso può trovare il suo equilibrio" width="100%">
</p>

<p align="center">
  <strong>Un percorso personale. Una storia verificabile. Più spazio per il futuro.</strong>
</p>

<p align="center">
  <a href="#la-visione">La visione</a> &nbsp;·&nbsp;
  <a href="#perché-la-blockchain">La blockchain</a> &nbsp;·&nbsp;
  <a href="#come-si-collegano-i-pezzi">L’ecosistema</a> &nbsp;·&nbsp;
  <a href="#a-che-punto-siamo">Il progetto oggi</a> &nbsp;·&nbsp;
  <a href="#inizia-da-qui">Documentazione</a>
</p>

---

## La visione

La vita è fatta di scelte, impegni e conseguenze che attraversano più ambiti.
Una bolletta imprevista può essere pagata, ma richiedere la rinuncia a qualcosa
per la casa. Un accordo può impegnare risorse che servirebbero altrove.

**BlockRock nasce per dare una forma leggibile a queste relazioni** e accompagnare
la persona verso una maggiore stabilità personale ed economica. Il percorso parte
dalla situazione reale, mette in luce le resistenze e aiuta a costruire, nel
tempo, una riserva per affrontare gli imprevisti.

Il **prisma**, ispirato all’Ikigai, invita a guardare insieme ciò che si ama,
le proprie capacità, il mondo intorno e le risorse disponibili. Non assegna un
voto alla vita: la persona mantiene il controllo del significato delle proprie
scelte e dei propri obiettivi.

![Anteprima del prisma interattivo Nexus con dati di esempio](docs/assets/nexus-prisma.png)

*Anteprima di Nexus con dati di prova. Le letture si conservano solo scegliendo «Salva lettura».*

### Un esempio concreto

Una persona registra un impegno per un acquisto e, nel frattempo, riceve una
bolletta imprevista. Il gateway personale conserva questi elementi; BlockRock
potrà mettere in evidenza il denaro impegnato e la necessità rimandata, per
aiutare la persona a valutare il proprio margine. Una futura riserva potrebbe
aiutarla ad assorbire l'imprevisto se contiene risorse disponibili. Oggi Nexus
legge impegni e date documentate da una fonte privata configurata per l'account, con consenso revocabile. L'analisi delle conseguenze è ancora da
realizzare.

## Perché la blockchain

BlockRock è progettato intorno a una blockchain per dare ai movimenti
**autorizzati** una storia verificabile. Firme, blocchi collegati e consenso tra
nodi autorizzati permettono di controllare l’integrità delle registrazioni e le
regole applicate. Un passaggio del percorso può così avere una rappresentazione
digitale verificabile, come traccia di un’azione compiuta.

La visione è arrivare a definire accordi, condizioni, limiti e transizioni in
modo chiaro e verificabile. I contratti per la riserva e l’integrazione con il
percorso personale sono **ancora da sviluppare**. Una registrazione non prova
da sola che un fatto esterno sia accaduto; la blockchain non garantisce
rendimenti né l’assenza di perdite.

## Come si collegano i pezzi

```mermaid
flowchart LR
    G["📁 Gateway personale<br/>documenti e impegni"] -- "sola lettura autorizzata" --> N["◈ Nexus<br/>quadro e prisma"]
    N -. "eventi autorizzati" .-> B["⛓ Blockchain<br/>storico verificabile"]
    N -. "percorso da definire" .-> R["◌ Riserva<br/>obiettivo di protezione"]
    S["♡ Sostenitori"] --> P["Sviluppo del progetto"]
```

*Le frecce tratteggiate indicano collegamenti o funzionalità da realizzare.*

| Elemento | Ruolo |
| --- | --- |
| **Gateway personale** | Organizza documenti, accordi e impegni su un NAS o PC scelto dalla persona. Collegamento agli archivi personali in sola lettura, per impegni e date documentate, assegnato al singolo account con consenso per categoria. |
| **Nexus** | Offre passi, obiettivi, interessi e prisma con storico. Il quadro delle fonti private o dei file scelti dalla persona si consulta con ricerca, filtri e ordinamento delle date documentate. |
| **Blockchain** | Il nodo Rust registra transazioni firmate in blocchi, con consenso Proof of Authority. Il collegamento con il percorso personale è futuro. |
| **Riserva** | È un obiettivo da costruire con risorse effettivamente disponibili. Regole di accumulo e gestione degli asset sono da definire. |

## Privacy come punto di partenza

Il progetto punta a elaborare i dati vicino alla persona, sul suo dispositivo o
su una rete privata, **senza telemetria personale verso sviluppatori o sponsor**.
Dati personali e documenti non vanno inseriti nella blockchain pubblica.
L’uso di un servizio esterno, compresa un’IA remota, comporta l’invio dei dati
scelti a quel servizio. Il finanziamento del progetto è separato dall’accesso ai
dati degli utenti.

## A che punto siamo

| Disponibile oggi | Ancora da costruire |
| --- | --- |
| Nodo Rust prototipale, transazioni firmate, blocchi e rete PoA | Contratti per il percorso e per la riserva |
| Nexus con account privati, obiettivi e passi personali | Altre fonti documentali e adattatori del gateway |
| Prisma con storico; gateway in sola lettura, consenso per categoria e revoca | Analisi delle relazioni tra gli eventi |
| Esportazione, ripristino e sincronizzazione con lo stesso servizio Nexus | Regole operative per il cuscinetto e l’eventuale gestione multi-asset |

Le letture del prisma sono scelte dalla persona e salvate nel suo account Nexus,
con note facoltative e possibilità di eliminarle; non vengono dedotte dai dati.
Il nodo è un prototipo e la sua mempool non è persistente. La riserva
e il capitale investito comportano rischi diversi e non assicurano guadagni.

## Inizia da qui

- **[Nexus](nexus/README.md)** — avvio locale, account e backup.
- **[Il nodo BlockRock](docs/nodo.md)** — avvio, rete, consenso e API.
- **[Gateway personale](docs/gateway-personale.md)** — collegamento privato, consensi e formato dei file.
- **[Visione del prodotto](docs/visione-prodotto.md)** — percorso, confini e principi.
- **[Roadmap](docs/roadmap.md)** — cosa è stato realizzato e cosa resta da definire.
- **[Monitoraggio metabolico](docs/hypothalamus.md)** — telemetria locale del nodo.
- **[BlockRock OS](os/linux/README.md)** — il nodo come immagine Linux minima, in RAM, su disco e in rete P2P.
- **[Revisore bare-metal](os/verifier/README.md)** — verifica la catena esportata senza sistema operativo.

<details>
<summary><strong>Esplora il repository</strong></summary>

| Cartella | Contenuto |
| --- | --- |
| [`blockrock-core/`](blockrock-core/) | Blocchi, transazioni, mempool e consenso. |
| [`zion-core/`](zion-core/) | Nodo, API REST/gRPC, rete P2P e monitoraggio. |
| [`nexus/`](nexus/) | Interfaccia e servizio dello spazio personale. |
| [`docs/`](docs/) | Visione, guide e documentazione tecnica. |
| [`iot/`](iot/), [`ml/`](ml/), [`lifeforge/`](lifeforge/) | Idee e documentazione iniziale per sviluppi futuri. |
| [`os/linux/`](os/linux/) | Immagine avviabile del nodo e relativi collaudi in QEMU. |
| [`os/verifier/`](os/verifier/) | Revisore bare-metal dell’export BRAU. |

</details>

## Crediti

L’avvio del [revisore bare-metal](os/verifier/README.md) (header Multiboot 1 e passaggio al long mode) deriva da `02-baremetal-os/boot.asm` di [llm.asm](https://github.com/alesha-pro/llm.asm), di Alexey Fateev, commit `9389c88`, con licenza MIT. La licenza originale è in [`os/verifier/LICENSE.llm.asm`](os/verifier/LICENSE.llm.asm).

## Licenza

Copyright (C) 2025–2026 BlockRockAdmin.

BlockRock è distribuito con la licenza [GNU AGPL-3.0](LICENSE.md), solo versione 3 (`AGPL-3.0-only`).
Chi modifica BlockRock e lo distribuisce, oppure lo offre ad altri come servizio in rete, deve pubblicare il codice completo delle modifiche con la stessa licenza.

Le versioni fino al commit `043ed15` (29/11/2026) restano disponibili con la licenza MIT con cui erano state pubblicate.
Per usare BlockRock con condizioni diverse dalla AGPL, apri una issue per chiedere una licenza separata al maintainer.

---

<p align="center">
  <strong>La persona al centro. La tecnologia al servizio del percorso.</strong><br><br>
  <a href="CONTRIBUTING.md">Contribuisci</a> ·
  <a href="https://github.com/BlockRockAdmin/BlockRock/issues">Segnala un problema</a> ·
  <a href="https://github.com/sponsors/BlockRockAdmin">Sostieni il progetto</a> ·
  <a href="LICENSE.md">Licenza AGPL-3.0</a>
</p>
