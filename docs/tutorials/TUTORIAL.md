# Tutorial: a first job in the simulator

Lesson 1 of the [training plan](../TRAINING_PLAN.md). You will make a plan from the example files and run it on the simulated machine. Nothing here moves a real machine.

You need a stable Rust toolchain (1.95 or newer) and a copy of the repository. Run every command from its folder.

## 1. Build the program

```bash
cargo build --release
```

## 2. Make a plan

`examples/board.pos` is the list of parts with their places and turns; `examples/feeders.csv` says where each kind of part is picked from.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` now holds the trips of the head: which part is picked from which feeder, in which order and with which nozzle. Open it and look at the first placements.

## 3. Run five steps in the simulator

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

The program runs the first five steps of the job on a simulated machine and saves where it stopped in `examples/job_state.json`. Run the same command again with a larger `--steps`: the job goes on from the parts already placed.

## 4. See which feeder goes in which slot

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Open the window

```bash
cargo run --release --features gui
```

Use the **Examples** button to load the example board, the **Produce** view to start, pause and step the job, and the general stop at the start of the tool bar to stop everything.

## What you have learned

* The parts, the feeders and the machine are three separate files.
* A plan is a file that can be read before anything runs.
* A job that was stopped goes on from where it stopped.

Next: lesson 2 of the training plan, the machine file.

## Lesson 2. The machine file

The machine is a settings file. Copy it, open the copy, change `read_max_ms` to `5` and run:

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

The program refuses the value and names the line and the range: a wrong value is never cut down to fit. Put the value back and run again. Delete the copy when you are done.

## Lesson 3. Packages and parts

Open `examples/packages.csv` and `examples/catalog.csv`: heights, tips and the size of a body. A part inherits what it does not say from its package.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

A tall part needs the head to travel higher, so a wrong height is a crash on a real machine. `check` names the parts with no feeder and the feeders that run out.

## Lesson 4. The setup sheet

Build the setup sheet of the example board for ten boards and read it from top to bottom:

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

It says which feeder goes in which slot, what is missing, which nozzle tips are needed, which calibrations are set, and ends with the mechanical checks to do before a calibration is blamed. The command ends with 1 when parts or settings are missing.

## Lesson 5. Stopping

Run three steps, keep the state, then open the window:

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Run the first command again with a larger `--steps`: the job goes on and ends as one that never stopped. In the window load the example, pause and step the job, then press the general stop (the button at the start of the tool bar, or Esc). Acknowledge it before anything moves again.

## Lesson 6. The driver

The driver writes the lines that a controller would receive; here the controller is simulated:

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` says what a profile holds. In the third command the controller halts at the fifth line: the driver does not guess, it stops, says so and the command ends with 1. Nothing here reaches a real machine.
