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

## Lektion 2. Die Maschinendatei

Die Maschine ist eine Einstellungsdatei. Kopieren Sie sie, öffnen Sie die Kopie, ändern Sie `read_max_ms` auf `5` und führen Sie aus:

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

Das Programm weist den Wert ab und nennt Zeile und Bereich: ein falscher Wert wird nie passend gekürzt. Setzen Sie den Wert zurück und führen Sie den Befehl erneut aus. Löschen Sie die Kopie am Ende.

## Lektion 3. Gehäuse und Bauteile

Öffnen Sie `examples/packages.csv` und `examples/catalog.csv`: Höhen, Düsen und die Größe eines Körpers. Ein Bauteil erbt von seinem Gehäuse, was es nicht selbst angibt.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

Ein hohes Bauteil verlangt, dass der Kopf höher fährt; eine falsche Höhe ist auf einer echten Maschine ein Zusammenstoß. `check` nennt die Bauteile ohne Zuführung und die Zuführungen, die leer werden.

## Lektion 4. Das Rüstblatt

Erzeugen Sie das Rüstblatt der Beispielplatine für zehn Platinen und lesen Sie es von oben nach unten:

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

Es sagt, welche Zuführung in welchen Platz gehört, was fehlt, welche Düsen gebraucht werden, welche Kalibrierungen gesetzt sind, und endet mit den mechanischen Prüfungen, die vor dem Verdacht auf eine Kalibrierung zu machen sind. Der Befehl endet mit 2, wenn Bauteile oder Einstellungen fehlen.

## Lektion 5. Anhalten

Führen Sie drei Schritte aus, speichern Sie den Stand und öffnen Sie das Fenster:

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Wiederholen Sie den ersten Befehl mit größerem `--steps`: der Auftrag läuft weiter und endet wie einer, der nie anhielt. Laden Sie im Fenster das Beispiel, pausieren und steppen Sie den Auftrag und drücken Sie den allgemeinen Stopp (Knopf am Anfang der Werkzeugleiste oder Esc). Quittieren Sie ihn, bevor sich wieder etwas bewegt.

## Lektion 6. Der Treiber

Der Treiber schreibt die Zeilen, die eine Steuerung erhalten würde; hier ist die Steuerung simuliert:

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` sagt, was ein Profil enthält. Im dritten Befehl bricht die Steuerung bei der fünften Zeile ab: der Treiber rät nicht, er hält an, sagt es und der Befehl endet mit 2. Nichts davon erreicht eine echte Maschine.
