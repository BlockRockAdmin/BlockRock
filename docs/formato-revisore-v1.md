# Formato BlockRock per il revisore (BRAU v1)

Un export BRAU contiene i blocchi in ordine dalla genesi alla punta. Il revisore
riceve separatamente un profilo fidato con la genesi attesa e le chiavi PoA
autorizzate. Il formato di esportazione conserva i campi del nodo necessari
all’audit.

## Codifica binaria

Tutti gli interi sono senza segno, little-endian, della larghezza indicata.
I campi si susseguono senza spaziatura o padding. Una stringa è una lunghezza
`u32` seguita da quel numero di byte UTF-8 validi. Lunghezze e confronti
riguardano i byte, senza normalizzazione Unicode né terminatori. Un record è
una lunghezza `u32` seguita dal suo corpo, con la lunghezza del corpo calcolata
escludendo il prefisso stesso.

Ogni opzione inizia con un tag `u8`. Il tag `0x00` indica assenza e termina
l’opzione. Il tag `0x01` è seguito dal valore. I tag rimanenti sono invalidi.
Per una firma presente, il valore è una sequenza di 64 byte Ed25519 raw,
senza prefisso di lunghezza. Il payload presente segue la codifica delle
stringhe, anche quando vale la stringa vuota.

### File

| Ordine | Campo | Codifica |
| --- | --- | --- |
| 1 | Magic | 4 byte ASCII `BRAU` (`42 52 41 55` in hex) |
| 2 | Versione | `u16`, valore 1 |
| 3 | Numero di blocchi | `u32`, da 1 a 10.000 inclusi |
| 4 | Blocchi | Il numero dichiarato di record blocco |

Il file intero può contenere al massimo **16 777 216 byte (16 MiB)**, inclusi
intestazione e prefissi. Ogni lunghezza dichiarata deve rientrare in questo
massimo e nel contenitore corrente. Un record transazione è contenuto nel
record blocco. Il parser controlla che i byte siano disponibili prima di
sottrarli dal contenitore o calcolare un offset, così che una lunghezza o un
conteggio ostile non possa causare overflow. Il conteggio delle transazioni
è il numero esatto di record da leggere, senza riservare memoria in base al
solo conteggio. Dopo l’ultimo campo di ogni record e dopo l’ultimo blocco è
richiesto il consumo esatto del contenitore.

### Corpo del record blocco

| Ordine | Campo | Codifica |
| --- | --- | --- |
| 1 | Indice | `u32` |
| 2 | Timestamp | `u64` (secondi Unix) |
| 3 | Numero di transazioni | `u32` |
| 4 | Transazioni | Il numero dichiarato di record transazione, in ordine |
| 5 | Autorità | Stringa |
| 6 | Hash precedente | Stringa, `0` ASCII per la genesi |
| 7 | Hash del blocco | Stringa, 64 caratteri hex minuscoli in un blocco valido |
| 8 | Sigillo PoA | Opzione di firma |

### Corpo del record transazione

| Ordine | Campo | Codifica |
| --- | --- | --- |
| 1 | ID | Stringa, 64 caratteri hex minuscoli in una transazione valida |
| 2 | Mittente | Stringa |
| 3 | Destinatario | Stringa |
| 4 | Importo | `u64` in unità minime |
| 5 | Nonce | `u64` |
| 6 | Payload | Opzione di stringa |
| 7 | Firma del mittente | Opzione di firma |

## Profilo fidato

Il profilo si ottiene da una fonte fidata e si consegna al revisore
indipendentemente dall’export. Il revisore usa il profilo anche quando il
`chain.json` di origine contiene chiavi o nomi differenti. Per l’oracolo host
il profilo è un oggetto JSON UTF-8 con questi membri.

| Campo | Valore |
| --- | --- |
| `genesis_hash` | Hash atteso della genesi |
| `authorities` | Array di oggetti con `name` (stringa UTF-8) e `public_key` (32 byte della chiave pubblica Ed25519 in hex) |
| `tip` | Facoltativo o `null`. Quando presente, oggetto con `height` (`u32` da 0 a 9.999) e `hash` (hash atteso della punta) |

Gli hash di profilo e le chiavi sono espressi con 64 caratteri hex minuscoli.
Il loader host respinge campi sconosciuti, membri ripetuti dei singoli oggetti,
nomi di autorità duplicati e chiavi che Dalek 2.1.1 rifiuta in
`VerifyingKey::from_bytes`. La corrispondenza del nome è esatta. L’ordine
dell’array è irrilevante, le fixture lo ordinano per nome. L’array può essere
vuoto per un export di sola genesi.

`tip.height` è l’indice della punta, con la genesi a quota zero. Quando il
checkpoint è presente, richiede esattamente altezza e hash indicati. Senza
checkpoint viene accettato qualunque prefisso valido che inizi dalla genesi
fidata. Il revisore bare-metal riceve il profilo nel formato BRPF v1 descritto
in appendice.

## Byte di consenso

`||` indica concatenazione. Per l’ID, il messaggio
`Transaction::signing_payload()` contiene i seguenti byte.

```text
"blockrock.transaction.v1" ASCII
|| len_u64_le(mittente UTF-8) || mittente UTF-8
|| len_u64_le(destinatario UTF-8) || destinatario UTF-8
|| importo_u64_le || nonce_u64_le
|| [0x01 || len_u64_le(payload UTF-8) || payload UTF-8, se presente]
```

L’ID è SHA-256 di quel messaggio, codificato in hex minuscolo. Il payload
assente contribuisce zero byte. Il payload presente ma vuoto contribuisce un
byte `0x01` seguito da otto byte zero. Le lunghezze di questo preimage sono
`u64`. Il framing in tabella usa `u32`.

Il preimage di `Block::calculate_hash()` comprende i seguenti byte.

```text
indice_u32_le || timestamp_u64_le
|| (id ASCII || mittente UTF-8 || destinatario UTF-8
    || importo_u64_le || nonce_u64_le || [firma tx raw, se presente])*
|| hash_precedente ASCII || autorità UTF-8
```

La parte tra parentesi ricorre per ciascuna transazione nell’ordine del
blocco. Si calcola Blake2b512 (`blake2` 0.10.6), si prendono i primi 32
byte del digest da 64 byte e li si codifica in 64 caratteri hex minuscoli.
Il framing dell’export, il payload della transazione in chiaro e il sigillo
PoA sono esclusi dal preimage. Il payload è impegnato dall’ID della
transazione. Per la genesi, `hash_precedente` è il singolo byte `0x30`.

Per un blocco dopo la genesi si verifica Ed25519 sul messaggio
`b"blockrock.block.v1" || hash_hex_ascii` con la chiave del profilo associata
all’autorità. L’oracolo usa `Block::verify_seal`, che applica `Verifier::verify`
di `ed25519-dalek` 2.1.1. La genesi è esente dal controllo di autorità e
sigillo. L’hash atteso da profilo vincola comunque i campi della genesi che
entrano nel suo hash, con il controllo degli ID per le eventuali transazioni.

## Genesi configurata e registrazioni

Il nodo costruisce il payload del record di genesi da SHA-256 della
configurazione canonica, in hex minuscolo. La preimmagine è:

```text
b"blockrock.genesis.v1"
|| nome(radice_PoA)
|| conteggio_autorità_u64_le
|| (nome(autorità) || chiave_PoA_raw_32)*
|| conteggio_conti_u64_le
|| (nome(conto) || chiave_conto_raw_32 || importo_u64_le)*
```

`nome(x)` codifica la lunghezza in byte UTF-8 come `u64` little-endian e
poi i byte del nome. Entrambe le mappe sono ordinate lessicograficamente
sui byte UTF-8 del nome. Il blocco 0 ha timestamp 0 e contiene questo unico
record, con mittente e destinatario `Genesis`, importo e nonce zero, firma
assente e payload pari al digest. Il nodo confronta l’intero blocco con
quello ricostruito localmente e lascia invariati saldi, nonce e indice
quando incontra il record.

Per una registrazione, il mittente è il nome nuovo, il destinatario è
`Registry`, importo e nonce sono zero e il payload è
`register:v1:<chiave pubblica Ed25519 in hex minuscolo>`. Il client firma
i byte canonici della transazione con la chiave corrispondente. Il blocco
PoA approva il legame, con saldo iniziale zero e nonce di spesa iniziale zero.

Entrambi i record usano il layout BRAU v1. Il revisore verifica come sempre
gli ID, i link, la genesi da profilo e i sigilli. Il nodo è responsabile
della ricostruzione del digest dalla configurazione fidata, della prova
di possesso e del replay dei conti. Un export legacy resta verificabile
con il proprio profilo.

## Esito e priorità degli errori

Il revisore controlla prima dimensione dell’input e intestazione. Poi, per
ciascun blocco, legge interamente il record e i suoi record transazione
nell’ordine dei campi. Sul blocco appena letto verifica in ordine indice,
link, hash, genesi da profilo (solo posizione 0) oppure autorità e sigillo,
quindi gli ID in ordine di transazione. Solo dopo tutti i blocchi controlla
i byte finali, l’altezza attesa e l’hash atteso della punta.

`block_index` è l’ordinale zero-based del record che ha causato il primo
errore, anche quando l’indice dichiarato è diverso. Vale `null` per gli
esiti globali, compresi i checkpoint, e per `ok`. Un campo o record con
lunghezza superiore a 16 MiB produce `length_limit` prima di tentare la
lettura dei byte dichiarati.

| Esito | Indice | Condizione |
| --- | --- | --- |
| `ok` | `null` | Audit superato |
| `export_limit` | `null` | File oltre 16 MiB |
| `empty_input` | `null` | File di zero byte |
| `magic` | `null` | Magic completo errato |
| `version` | `null` | Versione completa diversa da 1 |
| `empty_chain` | `null` | Conteggio blocchi pari a zero |
| `block_limit` | `null` | Conteggio blocchi oltre 10.000 |
| `length_limit` | Ordinale | Lunghezza di record o stringa superiore a 16 MiB |
| `truncated` | Ordinale o `null` nell’intestazione | Campo o record incompleto nel suo contenitore |
| `utf8` | Ordinale | Stringa non valida come UTF-8 |
| `option_tag` | Ordinale | Tag di opzione diverso da 0 o 1 |
| `record_trailing` | Ordinale | Byte residui in un record blocco o transazione |
| `trailing_bytes` | `null` | Byte residui nel file dopo i blocchi dichiarati |
| `index` | Ordinale | Indice dichiarato diverso dall’ordinale |
| `link` | Ordinale | Hash precedente errato, incluso il marcatore di genesi |
| `hash` | Ordinale | Hash del blocco diverso da quello ricalcolato |
| `genesis` | 0 | Hash della genesi diverso da quello atteso |
| `authority` | Ordinale | Nome del produttore assente dal profilo |
| `missing_seal` | Ordinale | Sigillo di un blocco successivo alla genesi assente |
| `seal` | Ordinale | Sigillo respinto con la chiave fidata |
| `transaction_id` | Ordinale | ID diverso da quello ricalcolato |
| `tip_height` | `null` | Altezza diversa dal checkpoint |
| `tip_hash` | `null` | Hash della punta diverso dal checkpoint |

Il perimetro v1 copre indici, link, hash, radice e checkpoint fidati, sigilli
PoA e ID delle transazioni. V1 **non verifica** le firme dei mittenti, le
regole dell’account `System`, i duplicati, la progressione dei nonce, i saldi,
gli overflow contabili o il limite del payload di 4 KiB applicato dal nodo.
Il replay completo tramite `Blockchain::validate()` ha bisogno delle chiavi
dei mittenti e dell’allocazione iniziale fidata oltre alle informazioni PoA.

## Esportazione e corpus

Dalla radice del repository si può esportare lo snapshot di esempio con il
relativo profilo di test.

```sh
cargo run --offline --locked -p blockrock-core-lib --example export_audit -- \
  blockrock-core/tests/fixtures/audit/chain.json \
  blockrock-core/tests/fixtures/audit/profile-tip.json audit.brau
cargo test --offline --locked -p blockrock-core-lib --test audit_vectors
```

L’esempio legge i blocchi da `chain.json`, verifica il profilo separato e
scrive il file BRAU. Il modulo host `blockrock_core::audit` espone
`TrustedProfile::from_json`, `export` e `verify`. L’oracolo richiama
`Block::calculate_hash`, `Block::verify_seal` e
`Transaction::has_valid_id`, che usa `Transaction::compute_id` e lo stesso
costruttore di messaggio di `Transaction::signing_payload`.

Il [manifest delle fixture](../blockrock-core/tests/fixtures/audit/manifest.json)
è un array JSON. Per ogni caso, `brau` e `profile` sono nomi di file relativi
alla directory del manifest, `outcome` è il codice atteso e `block_index`
la posizione attesa o `null`. Se compare `pad_to_bytes`, il runner deve
aggiungere byte zero dopo il file indicato fino alla dimensione esatta
richiesta. Nei casi con `replay_error`, `outcome` e `block_index` valgono per
BRAU v1, mentre `replay_error` riporta la categoria di rifiuto del replay del
nodo.

Il [file dei byte di consenso](../blockrock-core/tests/fixtures/audit/consensus.json)
abbina il nome del caso e l’indice del blocco al preimage, all’hash, al
messaggio del sigillo e al sigillo, in hex. Per ciascuna transazione riporta
messaggio firmato, ID e firma opzionale. Le firme usano seed di test da 32 byte
ripetuti (`01` per `validator-a`, `02` per `validator-b`, `03` per `Alice`,
`04` per `Bob` e `05` per `Nuovo`).
La genesi ha timestamp 0. Gli altri blocchi usano `1700000000 + indice`.

## Appendice · Profilo binario BRPF v1

Il modulo Multiboot 1 numero 0 contiene l’export BRAU. Il modulo numero 1
contiene il profilo fidato BRPF ottenuto separatamente. Tutti gli interi sono
little-endian e i campi si susseguono senza padding, come in BRAU.

| Ordine | Campo | Codifica |
| --- | --- | --- |
| 1 | Magic | 4 byte ASCII `BRPF` (`42 52 50 46` in hex) |
| 2 | Versione | `u16`, valore 1 |
| 3 | Genesi attesa | 32 byte raw dell’hash |
| 4 | Numero di autorità | `u32`, anche zero |
| 5 | Autorità | Per ciascuna, stringa del nome seguita da 32 byte raw della chiave pubblica Ed25519 |
| 6 | Checkpoint | Tag `u8`, con `0x00` per assente oppure `0x01` seguito da altezza `u32` e hash raw da 32 byte |

Ogni nome è una lunghezza `u32` in byte seguita da UTF-8 valido, secondo
la codifica delle stringhe BRAU, con un massimo di 16 MiB per nome.
Le autorità sono in ordine lessicografico strettamente crescente sui byte
UTF-8 dei nomi. Un nome duplicato, una chiave rifiutata da
`VerifyingKey::from_bytes` di Dalek 2.1.1 o un ordine errato rende invalido
il profilo. L’altezza del checkpoint è compresa fra 0 e 9.999. Tag sconosciuti,
troncamenti e byte residui rendono invalido il profilo.

Dalla radice, il convertitore valida il JSON con `TrustedProfile::from_json`
e scrive la rappresentazione binaria.

```sh
cargo run --offline --locked -p blockrock-core-lib --example profile_brpf -- \
  blockrock-core/tests/fixtures/audit/profile-tip.json profile.brpf
```

Il guest valida BRPF prima di avviare l’audit. Un profilo invalido produce
`profile`. Una consegna Multiboot invalida produce `boot`. Entrambi gli
esiti riguardano l’avvio e hanno indice assente. La tabella degli esiti BRAU
si applica dopo il caricamento del profilo.
