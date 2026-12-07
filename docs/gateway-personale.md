# Gateway personale e quadro locale

Il gateway personale conserva documenti e accordi sul NAS o PC scelto dalla
persona. Nexus può ora leggere una fonte configurata dall'amministratore del
servizio e assegnata a un solo account. La persona sceglie le categorie da
consentire e può revocarle da «Il mio quadro».

Il primo adattatore riguarda **impegni e scadenze documentate di un archivio personale**.
Legge un archivio preciso tramite file locale o SSH: non cerca altri documenti,
non modifica l'archivio e non richiede l'esposizione di un'API del NAS. Senza
configurazione privata e autorizzazione dell'account, non legge alcuna fonte.

## Uso in Nexus

In «Il mio quadro», seleziona le categorie della fonte e premi «Collega fonte».
«Aggiorna lettura» rilegge l'archivio; «Applica categorie e leggi» modifica il
consenso; «Disconnetti fonte» lo revoca. Non c'è lettura periodica: all'apertura
della pagina viene letta la prima fonte già autorizzata; le altre si aprono con
il relativo pulsante. Le autorizzazioni restano conservate nell'account.

Per l'archivio impegni, Nexus mostra nome, stato dichiarato, **rata contrattuale
indicata**, **prima rata indicata** e nome del documento di riferimento. «Archivio
modificato» è la data di modifica del file: non certifica l'attualità del debito.
Non vengono ricavati saldo residuo, pagamenti effettuati o prossima scadenza.
Un dato mancante o non valido impedisce la lettura; un errore rimuove il quadro
precedente dalla vista, senza presentarlo come aggiornato.

«Esplora il quadro» permette di cercare parole in titolo, nota e nome del
documento, senza distinzione di maiuscole e accenti. Puoi combinare categoria,
stato dichiarato e presenza della data; un intervallo limita le voci alle date
documentate comprese fra gli estremi, inclusi. Le voci senza data non rientrano
in un intervallo e sono segnalate come da verificare nella fonte.

L'ordine iniziale è quello della fonte. Puoi ordinare le date in senso crescente
o decrescente: le date assenti restano in fondo e quelle uguali mantengono
l'ordine originale. Il riepilogo conta le voci del quadro autorizzato; il conteggio
dei risultati distingue quelle visibili dopo i filtri. Non somma importi e non
interpreta una data storica come un debito scaduto. «Azzera filtri» ripristina la
vista completa. Ricerca e filtri operano nella pagina, senza richieste aggiuntive
alla fonte o salvataggi; si azzerano chiudendo o rileggendo il quadro.

I dati letti passano dal servizio Nexus e rimangono temporanei nella pagina.
Non vengono salvati nel percorso, nel localStorage o nei backup Nexus e non
vengono inviati a sviluppatori, sponsor, IA remote o blockchain. L'amministratore
del servizio e dei dispositivi può accedere ai dati: non è cifratura da dispositivo
a dispositivo. Il database conserva solo il consenso per account, fonte e categorie;
la cancellazione dell'account rimuove questi consensi attivi.

Il prisma è distinto dal quadro: le valutazioni e note salvate esplicitamente
sono conservate nell'account e incluse nelle esportazioni. Salvare una lettura
non allega le voci del gateway. L'analisi automatica delle relazioni e il calcolo
del margine economico restano da realizzare.

## Configurazione privata del servizio

L'amministratore prepara `server/data/gateway.json`, escluso da Git, leggibile
solo dall'utente che avvia Nexus (`chmod 600`). Il file deve appartenere a tale
utente. `npm run start:server` lo cerca accanto al database. La variabile
`NEXUS_GATEWAY_CONFIG` permette un altro percorso; impostata alla stringa vuota
disabilita tutte le fonti. Riavvia il servizio dopo una modifica.

Esempio **inventato**, da adattare solo nella configurazione privata:

```json
{
  "version": 1,
  "sources": [{
    "id": "impegni-personali",
    "ownerId": "id-account-nexus",
    "label": "Archivio impegni",
    "transport": "ssh",
    "sshHost": "nas-personale",
    "path": "/archivio/privato/impegni_piano.json",
    "adapter": "impegni-v1"
  }]
}
```

Per aggiornare un’installazione già configurata, usa `impegni-v1` come valore
di `adapter` per l’archivio impegni prima di riavviare il servizio. Il valore
`blockrock-v1` resta quello dei quadri nel formato generico. Conserva host,
percorsi, etichette personali e ID esclusivamente nella configurazione privata.

`ownerId` è l'ID interno dell'account nel database Nexus, non il nome utente.
La corrispondenza va verificata dall'amministratore prima di assegnare la fonte.
Host, percorsi e ID personali non devono essere pubblicati. Il browser riceve
solo identificatore e nome della propria fonte, categorie disponibili e consenso.
Un altro account non può elencarla né leggerla.

Con `transport: "file"`, ometti `sshHost` e usa un percorso assoluto leggibile
dall'utente del servizio. Con SSH occorrono Python 3 sul NAS, un alias già
configurato, autenticazione a chiave e chiave host verificata in `known_hosts`
dell'utente del servizio. La lettura non accetta password interattive e non
aggiunge automaticamente chiavi host. Configurare una fonte non autorizza da
solo la lettura: occorre il consenso nell'account.

### Configurazione SSH dedicata al servizio

Se SSH funziona dal terminale ma fallisce nel servizio, verifica il collegamento
con lo stesso isolamento di systemd (`PrivateTmp`, `NoNewPrivileges`). Alcuni
file di sistema inclusi dalla configurazione SSH personale possono apparire con
un proprietario diverso nel namespace del servizio ed essere rifiutati da SSH.

Il campo facoltativo `sshConfig` della fonte indica un file SSH dedicato, con
percorso assoluto, proprietà dell'utente del servizio e permessi `0600`. Nexus lo
passa a `ssh -F`; host, percorso del file e contenuto restano privati e non
vengono restituiti dall'API. Conservalo fuori dal repository. Senza questo campo
resta in uso la normale configurazione SSH dell'utente.

Esempio **inventato**: nella fonte aggiungi
`"sshConfig": "/configurazione/privata/gateway-ssh.conf"` e prepara il file con
le sole impostazioni necessarie al collegamento, adattando tutti i valori:

```sshconfig
Host nas-personale
  HostName nas.rete-privata.example
  User utente-nas
  IdentityFile /chiavi/private/nexus_ed25519
  UserKnownHostsFile /chiavi/private/known_hosts
  IdentitiesOnly yes
  BatchMode yes
  StrictHostKeyChecking yes
  ClearAllForwardings yes
```

La chiave host deve essere già verificata. Evita inclusioni di file non
necessari; mantieni le protezioni del servizio. Dopo la modifica riavvia Nexus
e verifica lettura e validazione nello stesso ambiente isolato. Gli errori di
SSH o timeout vengono distinti dagli errori di formato senza mostrare percorsi,
host o diagnostica remota. Il backup SQLite non include neppure questo file.

L'adattatore `impegni-v1` legge `versione: 1` e l'elenco `impegni`, con
campi `nome`, `stato`, `rata`, `prima_rata` e `fonte`. Accetta `attivo`, `previsto`,
`concluso`, `estinto`, `chiuso`; la rata deve avere al massimo due decimali e la
prima rata deve essere una data valida `YYYY-MM-DD`. Il riferimento mostra solo
il nome del file, senza aprire il documento originale. Gli altri campi non
vengono restituiti. Le fonti hanno limite di 1 MB e 500 voci.

Per archivi già nel formato sotto, usa `adapter: "blockrock-v1"`: sono disponibili
le tre categorie `impegno`, `spesa`, `necessita`, filtrate dal servizio secondo
il consenso dell'account. Il servizio legge il file configurato per validarlo;
il filtro limita le voci restituite al browser, non l'accesso dell'amministratore.

Gli endpoint autenticati sono `GET /api/gateway/sources`,
`PUT /api/gateway/grants/{id}` con `{"categories":["impegno"]}`,
`GET /api/gateway/snapshots/{id}` e `DELETE /api/gateway/grants/{id}` con `{}`.
Le modifiche richiedono origine valida, JSON e token CSRF della sessione.
L'API non accetta percorsi o host dal client. Il consenso viene ricontrollato
anche dopo la lettura, prima di restituire i dati.

I backup SQLite comprendono i consensi, ma **non** gli archivi sorgente, la
configurazione privata o le chiavi SSH. Questi richiedono una conservazione
separata. Ripristinare un vecchio database ripristina anche i consensi di allora:
controllali prima di riattivare il collegamento.

## File aperto manualmente

Resta disponibile «Apri un file del quadro da questo dispositivo». In questo
caso il browser legge il file localmente, senza inviarlo all'API o salvarlo
nell'account. Il nome della fonte e la data sono dichiarati nel file. Alla
ricarica occorre selezionarlo di nuovo.

Formato iniziale (tutti i dati sono inventati):

```json
{
  "format": "blockrock-gateway-v1",
  "source": "Esempio personale",
  "updatedAt": "2026-12-07T10:00:00Z",
  "items": [
    {"title": "Anticipo per un acquisto", "kind": "impegno", "status": "previsto", "note": "In attesa di rimborso", "amountCents": 4250},
    {"title": "Acquisto per la casa", "kind": "necessita", "status": "in_corso", "note": "Rimandato", "amountCents": null}
  ]
}
```

Sono ammessi stati `previsto`, `in_corso`, `concluso`; importi in centesimi di
euro oppure `null` se sconosciuti. Campi facoltativi: `updatedAtLabel` nel quadro,
`amountLabel`, `documentedDate` (`YYYY-MM-DD` oppure `null`), `dateLabel` e
`reference` nelle voci. I file precedenti restano leggibili. Una voce non valida
blocca l'intera anteprima. Non inserire copie personali nel repository o nella
blockchain. Nessuna modalità dispone transazioni o stima perdite.
