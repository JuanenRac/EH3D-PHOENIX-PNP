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
