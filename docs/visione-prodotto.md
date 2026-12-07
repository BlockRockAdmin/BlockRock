# Visione di prodotto di BlockRock

## Scopo

BlockRock affianca una persona che attraversa una crisi prolungata e la aiuta a
ricostruire, passo dopo passo, una vita economica e personale che senta propria.
Non impone un percorso standard e non definisce la persona attraverso la crisi.

La metafora guida è quella di un pianeta che si è sganciato dalla propria orbita.
BlockRock offre un'orbita d'emergenza: un sostegno temporaneo che aiuta a
ritrovare stabilità e movimento, rispettando le caratteristiche individuali.
Il percorso dovrebbe lasciare spazio alla persona per ritrovare e scegliere la
propria direzione.

## Il ruolo della blockchain

La blockchain è pensata come registro verificabile degli eventi che la persona
sceglie di autorizzare: una rappresentazione digitale di passaggi e movimenti
che hanno significato nel percorso. Firme, blocchi collegati e consenso fra
autorità permettono di controllare l'integrità dello storico e le regole del
nodo. L'obiettivo futuro è definire accordi, condizioni e transizioni verificabili
anche per la gestione della riserva, con regole comprensibili e controllo della
persona.

Oggi la catena è un prototipo: non implementa ancora contratti per il percorso
personale o la riserva, né il collegamento al gateway. Un fatto registrato è una
dichiarazione verificabile, non la prova automatica che il fatto sia avvenuto;
il consenso dipende dalle autorità configurate. Una blockchain non garantisce
rendimenti né rende corretti gli accordi o i dati inseriti.

## Ripartenza attraverso le azioni

La persona non deve raccontare o spiegare verbalmente la propria situazione per
poter iniziare. Può scegliere piccoli gesti quotidiani che la aiutino a
riprendere contatto con le attività comuni, per esempio cucinare, uscire,
incontrare un amico o riprendere una routine di base.

Un gesto completato può essere registrato come un `+1`: indica un passo compiuto,
non un voto, una diagnosi o una misura del valore della persona. La persona
decide quali azioni hanno senso per lei; può ripeterle, cambiarle, saltarle o
fermarsi senza penalità. Il punteggio non deve diventare un obiettivo che
sostituisce il benessere della persona.

## Tre percorsi collegati, ma distinti

BlockRock considera tre dimensioni del recupero:

1. **Attività quotidiane:** piccoli passi scelti dalla persona per riaprire
   spazio alle abitudini e alle relazioni.
2. **Direzione personale:** riscoperta di interessi, capacità, valori e obiettivi
   propri. Studio, lavoro o altre roadmap entrano nel percorso quando la persona
   li sente pertinenti.
3. **Stabilità finanziaria:** ricostruzione graduale delle risorse e degli
   obiettivi economici, con eventuali strumenti finanziari presentati in modo
   comprensibile, facoltativo e sotto il controllo della persona.

I progressi in una dimensione non devono essere trattati automaticamente come
progressi nelle altre. In particolare, un `+1` relativo alle attività quotidiane
non deve modificare il capitale, aumentare il rischio o attivare operazioni di
Giano.

## Rapporto con Giano

BlockRock è concepito come copia shadow di Giano nell'ambito del percorso di
accumulo. La logica che collega lo stato del percorso alle operazioni deve essere
esplicita, verificabile e definita dalla scaletta approvata. Uno stato di crisi
non deve indurre il sistema ad aumentare il rischio nel tentativo di recuperare
più rapidamente.

Prima dell'implementazione vanno specificati i livelli della scaletta, le
transizioni consentite, i limiti operativi e il significato di ciascun livello.
La scala non va dedotta automaticamente da informazioni personali o da un
punteggio di attività.

## Gateway personale, resistenze e cuscinetto

Un gateway scelto dalla persona può raccogliere spese, impegni, accordi anche
verbali, inventario e bisogni. BlockRock può aiutare a vedere come un vincolo
economico incide su altri aspetti della vita: proteggere un bilancio potrebbe
richiedere di rimandare qualcosa di importante per la casa. Il significato di
queste rinunce resta nella valutazione della persona, non in un punteggio imposto.

Il percorso da una situazione iniziale a una maggiore protezione può includere
una riserva per imprevisti e un'eventuale componente multi-asset distinta. Il
pavimento personale è un obiettivo di risorse disponibili, non una garanzia di
rendimento o di perdita massima. Il capitale a rischio può perdere valore.
La situazione personale non deve attivare automaticamente operazioni o
aumentare l'esposizione. Ogni regola operativa richiede specifica separata.

L'obiettivo è elaborare i dati localmente, senza telemetria personale verso
sviluppatori o sponsor. Un servizio esterno riceve solo i dati che la persona
sceglie di inviargli; i dati personali non devono essere inseriti nella catena
pubblica. Nexus dispone di un primo collegamento in sola lettura agli impegni
e alle date documentate di un archivio personale, con fonte privata assegnata all’account,
consenso per categoria e revoca. Il quadro resta temporaneo; l’analisi automatica
delle relazioni è futura. Configurazione e confini sono descritti in
[gateway-personale.md](gateway-personale.md).

## Confini del prodotto

BlockRock descrive difficoltà di vita dichiarate dalla persona, come problemi
finanziari, familiari o un lutto, e può adattare a esse il percorso di supporto.
Non assegna né presume diagnosi cliniche. Termini come depressione resistente,
depressione doppia e depressione bipolare appartengono all'ambito clinico e non
devono essere usati dall'app come stati dedotti o etichette per l'utente.

Le informazioni personali e finanziarie richiedono controllo e protezione
specifici. La blockchain non dovrebbe contenere dettagli personali della crisi;
un eventuale uso della catena va limitato a dati o attestazioni che la persona
abbia scelto consapevolmente di registrare.

## Primo perimetro funzionale

Un primo prototipo dovrebbe consentire alla persona di:

- scegliere un piccolo passo quotidiano e registrarlo volontariamente;
- definire interessi e obiettivi senza seguire un ordine prefissato;
- vedere un percorso economico spiegato e modificabile;
- controllare separatamente progressi personali e andamento finanziario;
- mettere in pausa o cambiare il percorso senza perdere i propri dati.

La scaletta operativa di Giano e le regole di accumulo restano da definire prima
di implementare qualsiasi automazione finanziaria.
