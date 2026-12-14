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

## Lección 2. El archivo de la máquina

La máquina es un archivo de ajustes. Cópielo, abra la copia, cambie `read_max_ms` a `5` y ejecute:

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

El programa rechaza el valor y dice la línea y el rango: un valor erróneo nunca se recorta para que quepa. Reponga el valor y vuelva a ejecutar. Borre la copia al terminar.

## Lección 3. Encapsulados y piezas

Abra `examples/packages.csv` y `examples/catalog.csv`: alturas, boquillas y tamaño de un cuerpo. Una pieza hereda de su encapsulado lo que no dice.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

Una pieza alta obliga al cabezal a viajar más arriba, así que una altura errónea es un choque en una máquina real. `check` nombra las piezas sin alimentador y los alimentadores que se agotan.

## Lección 4. La hoja de preparación

Genere la hoja de preparación de la placa de ejemplo para diez placas y léala de arriba abajo:

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

Dice qué alimentador va en qué ranura, qué falta, qué boquillas hacen falta, qué calibraciones están puestas y termina con las comprobaciones mecánicas que hay que hacer antes de culpar a una calibración. La orden acaba con 2 cuando faltan piezas o ajustes.

## Lección 5. Detener

Ejecute tres pasos, guarde el estado y abra la ventana:

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Repita la primera orden con un `--steps` mayor: el trabajo sigue y termina como el que nunca se detuvo. En la ventana cargue el ejemplo, pause y avance paso a paso el trabajo y pulse la parada general (el botón al principio de la barra de herramientas, o Esc). Reconózcala antes de que nada vuelva a moverse.

## Lección 6. El driver

El driver escribe las líneas que recibiría un controlador; aquí el controlador es simulado:

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` dice lo que contiene un perfil. En la tercera orden el controlador se detiene por un fallo en la quinta línea: el driver no adivina, se para, lo dice y la orden acaba con 2. Nada de esto llega a una máquina real.
