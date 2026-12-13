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
