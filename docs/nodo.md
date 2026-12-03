# Il nodo BlockRock

Il binario `node` di `zion-core` tiene insieme quattro cose: la catena
persistita su disco, l'API REST, il server gRPC e la rete P2P.

## Avvio

```bash
cp .env.example .env      # TRONGRIDAPIKEY e TRON_ADDRESS sono obbligatorie
cargo run --bin node
```

Al primo avvio il nodo genera il seed locale con permessi `0600` e crea la
catena. A ogni avvio ricostruisce il blocco 0 dalla configurazione locale,
lo confronta con quello su disco e valida tutti i blocchi. Il replay
ricostruisce saldi, nonce, chiavi dei conti e indice prima di aprire le API.
Gli archivi JSON precedenti sono incompatibili. Per avviare questa versione,
lascia l’archivio precedente al suo posto e imposta un nuovo `CHAIN_PATH`.

| Variabile | Default | A cosa serve |
| --- | --- | --- |
| `CHAIN_PATH` | `data/chain.json` | Archivio dei blocchi |
| `AUTHORITY_NAME` | `blockrock` | Identità locale usata per sigillare |
| `AUTHORITY_KEY_PATH` | `data/authority.key` | File del seed Ed25519 locale |
| `GENESIS_AUTHORITY` | Nome locale per la genesi a un solo nodo, altrimenti `blockrock` | Nome PoA scritto nel blocco 0 |
| `INITIAL_AUTHORITIES` | *(vuoto)* | Set PoA completo come coppie `nome:pubkey_hex` separate da virgola |
| `GENESIS_ACCOUNTS` | *(vuoto)* | Conti iniziali come terne `nome:pubkey_hex:importo` separate da virgola. Importo `u64`, anche zero |
| `REGISTRATION_POLICY` | `admin` | Ammissione delle registrazioni. `open` abilita REST e gossip per demo e test |
| `ADMIN_TOKEN` | *(assente)* | In modalità `admin`, valore richiesto nell’header `X-BlockRock-Admin` |
| `METABOLIC_WEBHOOK` | *(vuoto)* | Dove spedire le decisioni del monitoraggio |

## Genesi condivisa

Un nodo singolo senza variabili di genesi parte con la propria chiave come
unica autorità e con zero conti. Le chiavi pubbliche PoA sono stampate
all’avvio. Per una rete con più nodi distribuisci gli stessi
`GENESIS_AUTHORITY`, `INITIAL_AUTHORITIES` e `GENESIS_ACCOUNTS` a tutti i nodi.
Per esempio, sostituendo i segnaposto con chiavi pubbliche in hex da 32 byte:

```dotenv
GENESIS_AUTHORITY=validator-a
INITIAL_AUTHORITIES=validator-a:<chiave-a>,validator-b:<chiave-b>
GENESIS_ACCOUNTS=Alice:<chiave-alice>:100,Bob:<chiave-bob>:0
```

Ogni validatore usa il proprio `AUTHORITY_NAME` e seed. Se il seed locale
non corrisponde alla chiave PoA configurata per quel nome, l’avvio fallisce.
Un nodo con un nome assente dal set PoA parte come seguace. Il set PoA è
fissato alla genesi. Il record di metadati in `/blocks` impegna il nome della
radice, le chiavi PoA e le allocazioni nell’hash del blocco 0.

### Letture ancorate

`POST /sensors` è la telemetria viva: la lettura arriva, viene ritrasmessa su
`/sensors/stream` e sparisce. Nulla la trattiene.

`POST /sensors/commit` è l'altra metà. La lettura diventa una transazione a
importo **zero** dal sensore verso sé stesso: non muove valore, ma il dato
resta in catena firmato, e chi lo rilegge può verificarlo con la chiave
pubblica del sensore.

Il sensore deve essere nella genesi con la sua chiave, oppure avere una
registrazione già sigillata. Poi firma, esattamente come per un trasferimento, ma con il valore nel payload:

```json
POST /sensors/commit
{
  "sensor_id": "termometro",
  "value": "22.5",
  "nonce": 0,
  "signature": "<hex>"
}
```

Il valore viaggia come **stringa**, non come numero: la firma copre quei byte,
e riformattare `22.5` in `22.50` — o un `1.0` in `1` — darebbe byte diversi e
una firma invalida. Il nodo memorizza esattamente ciò che è stato firmato.

Una lettura alterata dopo la firma non passa: l'id della transazione è un hash
del contenuto, quindi la manomissione si vede prima ancora di controllare la
firma.

## Monitoraggio metabolico

L'ipotalamo campiona CPU, memoria, latenza ed errori ogni 15 secondi e decide
fra tre risposte: `hypertrophy` (serve più capacità), `atrophy` (ne avanza),
`maintain`. Entrambe le decisioni di cambiamento arrivano solo dopo che lo
stato si è confermato per più cicli: un picco isolato non muove niente, e un
istante di quiete non toglie capacità che serve un momento dopo.

Il nodo **non aziona nulla da sé**, per scelta: non ha credenziali cloud e non
tocca il socket Docker. Le decisioni sono leggibili su `GET /metabolism`, e se
imposti `METABOLIC_WEBHOOK` vengono anche spedite in POST JSON a quell'indirizzo.

```bash
METABOLIC_WEBHOOK=http://localhost:9000/metabolismo
```

Il corpo è lo stesso oggetto di `/metabolism`: azione, punteggio di stress,
cicli e vitali. Due dettagli che contano in esercizio:

- La notifica parte **solo quando la decisione cambia**. A un tick ogni 15
  secondi, rimandare `maintain` all'infinito sarebbe rumore; il segnale utile è
  il momento della transizione — rientro alla normalità compreso.
- Un webhook irraggiungibile **non ferma il monitoraggio**: l'errore viene
  registrato e il loop prosegue. La chiamata ha un timeout di 5 secondi, così
  un endpoint lento non trattiene il ciclo.

## API gRPC

Sulla porta **50051**, con reflection attiva (quindi `grpcurl` la esplora da
sé). Rispecchia la REST, e non per simmetria: entrambe le porte passano per la
stessa funzione di invio, così una regola come il divieto di conio vale su
tutte e due senza doverla scrivere due volte.

| Metodo | Cosa fa |
| --- | --- |
| `SubmitTransaction` | Invia un trasferimento o una lettura firmata |
| `GetTransaction` | Una transazione per id |
| `GetAccount` | Saldo, prossimo nonce e chiave pubblica |
| `GetBalances` | Tutti i saldi |
| `GetBlocks` | La catena completa |

```bash
grpcurl -plaintext localhost:50051 list blockrock.TransactionService
grpcurl -plaintext -d '{"name":"Alice"}' localhost:50051 \
  blockrock.TransactionService/GetAccount
```

Il campo `payload` è `optional` nel proto proprio per distinguere una
transazione senza dato da una con dato vuoto. Gli errori seguono la stessa
divisione della REST: `InvalidArgument` quando la richiesta è malfatta — firma,
nonce, fondi o destinatario sconosciuto — e `Internal` quando è il nodo a non farcela.

## Mempool e formazione dei blocchi

Una transazione accettata **non** viene sigillata subito: entra nel mempool e
aspetta. I blocchi si formano in due modi:

- **Il tick periodico**, ogni 5 secondi, svuota il mempool in un blocco.
- **La soglia**: se il lotto in attesa supera i 64 KiB, l'invio sigilla
  all'istante senza aspettare il tick, così una raffica non paga la latenza.

Prima la sigillatura avveniva a *ogni* invio, quindi ogni transazione otteneva
un blocco tutto suo e il tick trovava sempre il mempool vuoto: il batching non
succedeva mai.

La soglia è in **byte**, non in numero di transazioni, perché da quando esiste
il payload le transazioni non hanno più dimensione uniforme: contarle
misurerebbe la cosa sbagliata.

### I due tetti

Accumulare invece di sigillare subito rende necessari due limiti che prima non
servivano, perché il mempool non conteneva mai più di un elemento:

| Limite | Valore | Perché |
| --- | --- | --- |
| Payload per transazione | 4 KiB | Nessun budget complessivo regge un singolo elemento più grande del budget |
| Mempool | 1 MiB | Accumulare senza tetto è memoria illimitata offerta a chi sa firmare |

Il tetto sul payload è una **regola di consenso**, non un controllo dell'API:
vale anche per i blocchi che arrivano dai peer, altrimenti basterebbe entrare
dalla porta P2P per aggirarlo.

### Quando il nodo è pieno

Niente viene scartato in silenzio: il mempool è l'unico ingresso, e ogni rifiuto
torna al client con il motivo. Ma i rifiuti non sono tutti uguali, e la
differenza è ciò che permette a un client di comportarsi bene.

| Condizione | REST | gRPC | Riprovare? |
| --- | --- | --- | --- |
| Firma, nonce, duplicato, fondi | `400` | `InvalidArgument` | No: l'esito non cambia |
| Payload oltre 4 KiB | `400` | `InvalidArgument` | No |
| Mempool pieno | `429` + `Retry-After` | `ResourceExhausted` | **Sì**, dopo l'attesa |

Il mempool pieno è l'unico caso transitorio: la transazione è valida, è il nodo
a non avere spazio adesso. Dirlo con un `400` direbbe al client «la tua
richiesta è sbagliata, non insistere» — l'opposto del segnale utile. Il `429`
porta un `Retry-After` pari al tempo di blocco, cioè l'attesa entro cui il
prossimo blocco libera il pool; su gRPC, `ResourceExhausted` è il codice che le
retry policy riconoscono come ritentabile.

Gli altri due casi sono invece definitivi, e vale la pena sapere perché:

- **Fondi esauriti dalla coda.** Il disponibile è il saldo in catena meno quanto
  il mittente ha già accodato. Dopo il blocco il saldo scende esattamente di
  quella cifra, quindi il disponibile resta lo stesso: aspettare non aiuta.
- **Nonce.** L'atteso è il nonce in catena più la coda del mittente. Dopo il
  blocco la catena assorbe la coda e l'atteso non cambia.

Un sensore impazzito, quindi, non riesce né a gonfiare la memoria del nodo — il
tetto di 1 MiB lo ferma — né a spendere più di quanto ha, e in entrambi i casi
riceve una risposta che gli dice cosa fare.

### Sequenze dallo stesso mittente

Un mittente può accodare più transazioni di fila senza aspettare un blocco fra
l'una e l'altra: i nonce proseguono contando anche ciò che è già in coda, e i
fondi disponibili sono il saldo in catena meno quanto è già accodato. Una
sequenza con un buco resta rifiutata.

Per vederlo funzionare:

```bash
cargo run --example sensor_client
```

L’esempio registra un sensore, aspetta la conferma e firma cinque letture di fila.
In modalità `admin`, eseguilo con `ADMIN_TOKEN` nell’ambiente e punta all’autorità.

## Consenso

Proof of Authority vero: ogni blocco oltre al genesis porta una firma
dell'autorità che lo ha prodotto, e la validazione rifiuta blocchi non
sigillati, sigillati male o firmati da un nome non autorizzato. Il genesis
resta non firmato perché è la radice della fiducia.

Le transazioni portano un **nonce per mittente**: rigiocare una transazione già
firmata fallisce perché quel nonce è stato consumato. Gli importi sono interi
nell'unità minima, mai in virgola mobile. Saldi e nonce si muovono transazione
per transazione durante la validazione, quindi due trasferimenti nello stesso
blocco non possono spendere gli stessi fondi.

Il mittente riservato `System` conia nei blocchi PoA. È privo di saldo,
firma e nonce di spesa. Tutti gli accrediti, incluso il conio, richiedono un
destinatario già registrato alla genesi o in un blocco precedente. Il conio
può essere inserito da chi sigilla e rimane escluso dalla coda.

## API REST

| Metodo | Percorso | Cosa fa |
| --- | --- | --- |
| `GET` | `/blocks` | La catena completa |
| `GET` | `/balances` | Tutti i saldi |
| `GET` | `/accounts/<nome>` | Saldo e **prossimo nonce** da usare |
| `POST` | `/accounts` | Accoda una registrazione firmata |
| `POST` | `/transactions` | Invia un trasferimento già firmato |
| `GET` | `/health`, `/metabolism`, `/modules` | Stato del nodo |
| `POST` | `/sensors`, `GET /sensors/stream` | Telemetria viva, effimera |
| `POST` | `/sensors/commit` | Ancora una lettura **firmata** in catena |

### Registrazione

Per un conto nuovo il client firma come mittente il nome scelto, con
destinatario `Registry`, importo e nonce zero e payload
`register:v1:<chiave pubblica hex minuscola>`. Si può costruire il messaggio
in Rust con `Transaction::registration(name, &signing_key)`.

```bash
curl -X POST localhost:8000/accounts -H 'Content-Type: application/json' \
     -H "X-BlockRock-Admin: ${ADMIN_TOKEN}" \
     -d '{"name":"Nuovo","public_key":"<hex 32 byte>","signature":"<hex 64 byte>"}'
```

La risposta `202` con `id` e `pending` indica l’accodamento. Il sigillo
dell’autorità approva la registrazione per tutta la rete. Dopo il sigillo,
`GET /accounts/Nuovo` restituisce chiave, saldo zero e prossimo nonce zero.
Il primo che registra in catena un nome libero lo ottiene. Questa regola
consente lo squatting dei nomi anche con prova di possesso della chiave.
I nomi occupano da 1 a 128 byte UTF-8, senza caratteri di controllo o spazi
iniziali o finali. `System`, `Registry`, `Genesis` e i nomi PoA sono
riservati. Un nome già registrato produce `409`.

Con `admin` invia la richiesta direttamente all’autorità che sigilla. Senza
token configurato, o con header assente o errato, il nodo risponde `403`.
Con `open` il nodo accoda anche le registrazioni propagate via gossip.

### Trasferimenti

Leggi il nonce con `GET /accounts/<nome>` e firma il trasferimento. Per esempio,
dopo che Alice e Bob sono registrati:

```bash
curl -X POST localhost:8000/transactions -H 'Content-Type: application/json' \
     -d '{"sender":"Alice","receiver":"Bob","amount":30,"nonce":0,"signature":"<hex 64 byte>"}'
```

Un destinatario sconosciuto produce `400` in REST e `InvalidArgument` in gRPC.

La firma copre il payload canonico della transazione, non il JSON. Il payload è
la concatenazione di:

```
b"blockrock.transaction.v1"
len(sender) as u64 LE || sender
len(receiver) as u64 LE || receiver
amount as u64 LE
nonce as u64 LE
[0x01 || len(payload) as u64 LE || payload, se presente]
```

e l'id della transazione è `sha256` dello stesso payload, quindi è il nodo a
calcolarlo: un client non può sceglierselo. In Rust:

```rust
let payload = Transaction::unsigned(sender, receiver, amount, nonce).signing_payload();
let signature = hex::encode(signing_key.sign(&payload).to_bytes());
```

Un rifiuto risponde con lo stato giusto e un JSON `{"error": "..."}` che dice
cosa non è andato (nonce sbagliato, fondi insufficienti, firma non valida).

## Sincronizzazione fra nodi

I nodi si scoprono via mDNS e parlano il protocollo `/blockrock/sync/2.0.0`
(libp2p request-response, payload JSON):

- alla prima comparsa di un peer gli si chiede `GetChain`; la sua catena viene
  adottata solo se è **più lunga**, condivide il nostro **genesis** ed è valida
  da zero (link, hash, sigilli, firme, nonce, saldi);
- ogni blocco sigillato dall'API viene annunciato con `NewBlock` a tutti i peer
  connessi. Chi lo riceve lo appende se estende la sua punta, lo ignora se lo ha
  già, e chiede la catena intera se non combacia;
- la catena viene riscritta su disco dopo ogni blocco accettato, anche quando
  arriva dalla rete.

Il nodo inoltra agli altri peer connessi ciascun blocco appena accettato.
Annunci e snapshot portano soltanto blocchi. I nodi verificano i sigilli con
le chiavi PoA della genesi locale e ricostruiscono i conti applicando le
registrazioni approvate in catena.

Per vedere il tutto senza configurare niente:

```bash
cargo run --example sync_demo
```

### Transazioni ricevute da un nodo non validatore

REST e gRPC possono accodare transazioni anche su un nodo che non è autorità.
Il nodo le inoltra ai peer connessi, che possono inoltrarle ancora fino a un
validatore. Il blocco sigillato torna attraverso gli stessi collegamenti e
rimuove dalle code le transazioni confermate. Un non validatore non tenta di
sigillare neppure quando la propria coda supera la soglia del lotto.

La propagazione usa `/blockrock/transactions/2.0.0`. Ogni peer deve
condividere la genesi e usare la versione 2 di entrambi i protocolli P2P.

Al primo collegamento entrambi i nodi chiedono la catena del peer, anche sul
lato che riceve la connessione: il nodo che ha aperto il collegamento può
avere uno stato più recente del validatore.

Ogni messaggio porta la transazione firmata e l’hash della genesi. Il
ricevente applica gli stessi controlli di ID, chiave, firma, nonce, fondi e
limiti della coda. La chiave nel payload della registrazione serve a
verificare la prova di possesso. Diventa una chiave del registro quando
un blocco valido conferma la transazione.

Le ricevute distinguono questi stati:

| Stato | Significato |
| --- | --- |
| `Accepted` | Transazione accodata in RAM dal peer |
| `Known` | Già presente nella sua mempool |
| `Confirmed` | Già presente nella sua catena; il mittente può recuperare il blocco |
| `Busy` / `Rejected` | Non accodata: coda piena o controlli non superati |

Il nodo controlla la propria coda ogni 500 ms e dopo gli eventi di rete.
Mantiene al massimo 16 richieste pendenti per peer e una per mittente, così
i nonce arrivano nell'ordine corretto. Un errore di consegna, un rifiuto o
una coda piena comportano un'attesa di 2 secondi per quella transazione;
non bloccano gli altri mittenti. I duplicati non vengono riaccodati.

Le ricevute di accodamento scadono dopo due tempi di blocco, oggi 10 secondi:
se manca la conferma locale, il nodo riprova. Una risposta `Confirmed`
richiede una sincronizzazione della catena, limitata a una richiesta per
peer ogni 10 secondi, per recuperare anche un annuncio di blocco perso.
Il nuovo snapshot viene validato con le regole già esistenti. Le cache delle
transazioni seguono soltanto quelle ancora in attesa e peer connessi; una nuova
connessione riceve anche ciò che era stato accodato prima del collegamento.

La prova completa usa nodi e chiavi temporanei, senza TronGrid:

```bash
cargo test -p zion-core --test p2p_transactions
```

Il test invia una sequenza dalla REST di un nodo non validatore, attraversa
un relay, conferma sul validatore e verifica il ritorno del blocco e i saldi
su tutti e tre. Verifica anche un ciclo di collegamenti e il recupero dopo
la perdita deliberata dell'annuncio di conferma.

La risposta dell'API continua a significare **accettazione in RAM**, non
persistenza o finalità. Mempool e ricevute restano volatili: un arresto prima
della conferma può perdere transazioni. L'identità dei conti conserva il
modello corrente di prima registrazione della chiave; la registrazione
firmata on-chain e la durabilità della coda restano lavori successivi.

## Limiti noti

- **Nessuna finalità o quorum**: il nodo adotta una catena valida più lunga che
  condivide il genesis. Non risolve automaticamente due fork validi della stessa
  lunghezza e non richiede un quorum prima di considerare definitivo un blocco.
- **Gestione delle autorità limitata**: i validatori iniziali si configurano
  alla creazione della catena; non c'è ancora una procedura di governance per
  aggiungerli, rimuoverli o ruotarne le chiavi su una rete attiva.
- **Le chiavi dei conti non sono on-chain**: viaggiano insieme ai blocchi nei
  messaggi di sync (una registrazione già nota non viene mai sovrascritta).
  Registrarle con una transazione dedicata è la soluzione pulita.
- **Persistenza semplice**: la catena viene salvata in un unico file JSON. È
  adatta al prototipo, ma va riprogettata per catene grandi e operatività
  continuativa.
