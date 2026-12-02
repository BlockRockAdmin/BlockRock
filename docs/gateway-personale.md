# Gateway personale e quadro locale

Il gateway personale permette di conservare e organizzare documenti, accordi,
spese e necessità su NAS o PC locale. La persona sceglie quali dati condividere
con BlockRock per ottenere riscontri sul proprio percorso. Cecchina Hub è un
esempio di gateway; il
collegamento automatico e il controllo degli accessi per categoria sono da
realizzare. Nessun gateway è collegato automaticamente.

Nexus offre in «Il mio quadro» un'anteprima temporanea di un file JSON scelto
manualmente. Il browser legge il file localmente; non lo invia all'API, non lo
salva nell'account e lo elimina dalla vista quando si cambia pagina o si
ricarica. Non è un backup o una sincronizzazione. Il nome della fonte e la data
sono dichiarati nel file, non verificati autonomamente. L'anteprima non calcola
saldi, non stima perdite e non dispone transazioni.

Il prisma nella stessa pagina è distinto dall'anteprima del gateway: le letture
e le note che la persona salva esplicitamente sono conservate nel suo account e
incluse nelle esportazioni Nexus. Il file del gateway rimane temporaneo e non
viene allegato al percorso quando si salva una lettura.

Formato iniziale (i dati sotto sono inventati):

```json
{
  "format": "blockrock-gateway-v1",
  "source": "Esempio personale",
  "updatedAt": "2026-11-06T10:00:00Z",
  "items": [
    {"title": "Anticipo per un acquisto", "kind": "impegno", "status": "previsto", "note": "In attesa di rimborso", "amountCents": 4250},
    {"title": "Acquisto per la casa", "kind": "necessita", "status": "in_corso", "note": "Rimandato", "amountCents": null}
  ]
}
```

Sono ammessi tipi `impegno`, `spesa`, `necessita`; stati `previsto`, `in_corso`,
`concluso`; importi in centesimi di euro oppure `null` se sconosciuti. Il file è
limitato a 1 MB e 500 voci; una voce non valida blocca l'intera anteprima.
Non inserire copie personali nel repository o nella blockchain.
