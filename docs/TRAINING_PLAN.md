# Training plan

A path from nothing to a job that has been planned, simulated and checked, in six short lessons. Every lesson uses the example files of the repository and the simulated machine: nothing here moves a real machine, and a lesson that ends well proves only that the files and the plan are consistent.

The first lesson is written out in the eight languages of the program: [tutorials](tutorials/TUTORIAL.md).

| Lesson | What you do | What you should be able to say afterward |
|---|---|---|
| 1. A first job | Make a plan from a list of parts and a list of feeders and run it in the simulator (the tutorial). | Which file says where the parts are, which says where they are picked from, and what the plan holds. |
| 2. The machine file | Open `examples/machine.cfg`, change one value and see the validator refuse a wrong one with its line. | That the machine is a settings file and that a wrong value is refused, never cut down. |
| 3. Packages and parts | Read `examples/packages.csv` and `examples/catalog.csv`: heights, tips and the size of a body. | Why a tall part needs more height to travel and why a part inherits what it does not say from its package. |
| 4. The setup sheet | Build the setup sheet of the example board and read it from top to bottom, including the mechanical checks at the end. | Which feeder goes in which slot, what is missing and which checks to do on the real machine before a calibration is blamed. |
| 5. Stopping | Pause, step and resume a simulated job in the window, use the general stop, and save and resume a job. | That a job saved and resumed ends as the one that never stopped, and where the general stop is. |
| 6. The driver | Run the driver against the simulated Marlin and Klipper of the examples and read the lines it writes. | The lines that a move, a pick and a place become, and what the driver does when the controller does not answer. |

## Rules for every lesson

* Use copies of the example files; keep the originals.
* Read the codes of error: each one has a number, a meaning and a way to put it right (they are listed in the README).
* Do not connect a real machine until the lessons end well and a person who knows the machine has read the [design guide](DESIGN_GUIDE.md) and the setup sheet.
