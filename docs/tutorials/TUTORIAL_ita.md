# Tutorial: un primo lavoro nel simulatore

Lezione 1 del [piano di formazione](../TRAINING_PLAN.md). Creerai un piano dai file di esempio e lo eseguirai sulla macchina simulata. Niente di questo muove una macchina reale.

Ti serve una toolchain Rust stabile (1.95 o più recente) e una copia del repository. Esegui ogni comando dalla sua cartella.

## 1. Compila il programma

```bash
cargo build --release
```

## 2. Crea un piano

`examples/board.pos` è l'elenco dei componenti con posizioni e rotazioni; `examples/feeders.csv` dice da dove si preleva ogni tipo di componente.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` contiene ora i viaggi della testa: quale componente si preleva da quale alimentatore, in quale ordine e con quale ugello. Aprilo e guarda i primi posizionamenti.

## 3. Esegui cinque passi nel simulatore

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

Il programma esegue i primi cinque passi del lavoro su una macchina simulata e salva dove si è fermato in `examples/job_state.json`. Ripeti il comando con un `--steps` più grande: il lavoro riprende dai componenti già posizionati.

## 4. Vedi quale alimentatore va in quale alloggiamento

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Apri la finestra

```bash
cargo run --release --features gui
```

Usa il pulsante **Examples** per caricare la scheda di esempio, la vista **Produce** per avviare, mettere in pausa e far avanzare il lavoro passo dopo passo, e l'arresto generale, all'inizio della barra degli strumenti, per fermare tutto.

## Cosa hai imparato

* I componenti, gli alimentatori e la macchina sono tre file distinti.
* Un piano è un file che si può leggere prima che qualcosa giri.
* Un lavoro fermato riprende da dove si era fermato.

Avanti: la lezione 2 del piano di formazione, il file della macchina.

## Lezione 2. Il file della macchina

La macchina è un file di impostazioni. Copialo, apri la copia, porta `read_max_ms` a `5` ed esegui:

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

Il programma rifiuta il valore e indica la riga e l'intervallo: un valore errato non viene mai tagliato per farlo rientrare. Ripristina il valore ed esegui di nuovo. Alla fine cancella la copia.

## Lezione 3. Package e componenti

Apri `examples/packages.csv` ed `examples/catalog.csv`: altezze, ugelli e dimensione di un corpo. Un componente eredita dal suo package ciò che non dichiara.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

Un componente alto obbliga la testa a viaggiare più in alto, quindi un'altezza errata è un urto su una macchina vera. `check` elenca i componenti senza feeder e i feeder che si esauriscono.

## Lezione 4. La scheda di preparazione

Crea la scheda di preparazione della scheda di esempio per dieci schede e leggila dall'alto in basso:

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

Dice quale feeder va in quale posto, che cosa manca, quali ugelli servono, quali calibrazioni sono impostate, e termina con i controlli meccanici da fare prima di dare la colpa a una calibrazione. Il comando termina con 2 quando mancano componenti o impostazioni.

## Lezione 5. Fermare

Esegui tre passi, conserva lo stato e apri la finestra:

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Ripeti il primo comando con un `--steps` più grande: il lavoro prosegue e termina come uno mai fermato. Nella finestra carica l'esempio, metti in pausa, avanza passo per passo e premi l'arresto generale (il pulsante all'inizio della barra degli strumenti, o Esc). Confermalo prima che qualcosa si muova di nuovo.

## Lezione 6. Il driver

Il driver scrive le righe che riceverebbe un controllore; qui il controllore è simulato:

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` dice che cosa contiene un profilo. Nel terzo comando il controllore va in blocco alla quinta riga: il driver non indovina, si ferma, lo dice e il comando termina con 2. Nulla di tutto questo raggiunge una macchina vera.
