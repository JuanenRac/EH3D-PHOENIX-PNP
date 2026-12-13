# Tutorial: ein erster Auftrag im Simulator

Lektion 1 des [Schulungsplans](../TRAINING_PLAN.md). Du erstellst aus den Beispieldateien einen Plan und führst ihn auf der simulierten Maschine aus. Nichts davon bewegt eine echte Maschine.

Du brauchst eine stabile Rust-Toolchain (1.95 oder neuer) und eine Kopie des Repositorys. Führe jeden Befehl in dessen Ordner aus.

## 1. Das Programm bauen

```bash
cargo build --release
```

## 2. Einen Plan erstellen

`examples/board.pos` ist die Liste der Bauteile mit Positionen und Drehungen; `examples/feeders.csv` sagt, woher jede Art von Bauteil aufgenommen wird.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` enthält jetzt die Fahrten des Kopfes: welches Bauteil aus welcher Zuführung kommt, in welcher Reihenfolge und mit welcher Düse. Öffne die Datei und sieh dir die ersten Bestückungen an.

## 3. Fünf Schritte im Simulator ausführen

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

Das Programm führt die ersten fünf Schritte des Auftrags auf einer simulierten Maschine aus und speichert in `examples/job_state.json`, wo es angehalten hat. Führe den Befehl mit einem größeren `--steps` erneut aus: Der Auftrag geht bei den bereits bestückten Bauteilen weiter.

## 4. Sehen, welche Zuführung in welchen Platz gehört

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Das Fenster öffnen

```bash
cargo run --release --features gui
```

Lade mit der Schaltfläche **Examples** die Beispielplatine, starte, pausiere und schalte den Auftrag in der Ansicht **Produce** schrittweise weiter, und stoppe mit dem allgemeinen Stopp am Anfang der Werkzeugleiste alles.

## Was du gelernt hast

* Die Bauteile, die Zuführungen und die Maschine sind drei getrennte Dateien.
* Ein Plan ist eine Datei, die man lesen kann, bevor etwas läuft.
* Ein angehaltener Auftrag geht dort weiter, wo er angehalten wurde.

Weiter: Lektion 2 des Schulungsplans, die Maschinendatei.
