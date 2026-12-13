# Tutorial: un primer trabajo en el simulador

Lección 1 del [plan de formación](../TRAINING_PLAN.md). Vas a hacer un plan con los archivos de ejemplo y a ejecutarlo en la máquina simulada. Nada de esto mueve una máquina real.

Necesitas una cadena de herramientas de Rust estable (1.95 o más reciente) y una copia del repositorio. Ejecuta cada orden desde su carpeta.

## 1. Compila el programa

```bash
cargo build --release
```

## 2. Haz un plan

`examples/board.pos` es la lista de piezas con sus posiciones y giros; `examples/feeders.csv` dice de dónde se toma cada tipo de pieza.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` contiene ahora los viajes del cabezal: qué pieza se toma de qué alimentador, en qué orden y con qué boquilla. Ábrelo y mira las primeras colocaciones.

## 3. Ejecuta cinco pasos en el simulador

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

El programa ejecuta los cinco primeros pasos del trabajo en una máquina simulada y guarda dónde se detuvo en `examples/job_state.json`. Repite la orden con un `--steps` mayor: el trabajo continúa desde las piezas ya colocadas.

## 4. Mira qué alimentador va en qué ranura

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Abre la ventana

```bash
cargo run --release --features gui
```

Usa el botón **Examples** para cargar la placa de ejemplo, la vista **Produce** para iniciar, pausar y avanzar paso a paso el trabajo, y la parada general, al principio de la barra de herramientas, para detenerlo todo.

## Lo que has aprendido

* Las piezas, los alimentadores y la máquina son tres archivos distintos.
* Un plan es un archivo que se puede leer antes de que nada se ejecute.
* Un trabajo detenido continúa desde donde se detuvo.

Siguiente: la lección 2 del plan de formación, el archivo de la máquina.
