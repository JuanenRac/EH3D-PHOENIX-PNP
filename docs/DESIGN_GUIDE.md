# Design guide: a machine for placing parts, a printer and a mill

This guide is for a person who knows a 3D printer or a small milling machine and wants to understand what a machine that places electronic parts asks for that those two do not. It is written for this program and in its own words; it makes no claim about any particular machine, and nothing in it has been tried on one.

## What the three have in common

* A frame, rails and a gantry that put a tool at a place in X and Y, and a Z axis that lifts and lowers it.
* Stepper motors, belts or screws, and a controller that reads lines of G-code (the driver of this program writes them for Marlin and for Klipper).
* A home position found with end switches (or without them), and soft limits that keep the tool inside its travel.
* The same enemies of accuracy: slack, belts that stretch, a frame that bends, a table that is not flat.

## What is different

| | 3D printer | Mill | Machine for placing parts |
|---|---|---|---|
| The tool | A hot end that melts plastic | A cutter that removes material | A nozzle that holds a part with vacuum, and a pump that is switched |
| What is accurate | A tenth of a millimetre is usual | A few hundredths, with a rigid frame | A part of 0.4 by 0.2 mm must land on its pads: the error budget is a few hundredths |
| The work is | One long path | A path with cuts | Thousands of short trips: pick, carry, turn, place |
| What feeds the tool | A spool, slowly | Nothing | Feeders: tapes, tubes, trays, loose parts, each with its own place and its own faults |
| How it knows where things are | By counting steps | By counting steps | By counting steps and by looking: a camera finds the marks of the board and the turn of the part on the nozzle |
| What goes wrong | A clogged nozzle, a warped first layer | A broken cutter | A part that is not picked, is picked crooked, is lost on the way or is put on the wrong pad |

## What it means for the program

* **Every trip is planned.** The order of the placements, the feeder each part comes from, how many nozzles carry parts at once and the turn of each part are decided before anything moves; the plan is a file that can be read and compared.
* **Everything can be simulated.** The machine, the camera and the controller have simulated versions so that a job can be run, paused, stepped and saved without a machine. A simulation shows that the arithmetic holds; it does not show that a machine will do the same.
* **The machine is a file.** Its axes, limits, feeds, heights, tips and the lines it understands are values in a settings file with a validator that refuses a wrong value and says which line is wrong.
* **Stopping comes first.** A general stop is always in sight, a move that is outside the limits or over the greatest feed is refused and never cut down, and a stop that does not arrive is sent again.
* **Nothing is a fact until it was measured.** Heights, offsets and the slack of the axes are measured on the machine, and what has not been is said in the reports.

## Before blaming the program

Most bad placements come from the machine, not from the plan. The setup sheet ends with a list of mechanical checks (belts, pulleys, rails, frame, the board and its support, the nozzle, the vacuum, the cables, the camera and the feeders). Go through it before changing a calibration.

## Where to go next

* [Scope](SCOPE.md) says what the program is for and what it never decides.
* [Requirements](REQUIREMENTS.md) says what exists and how each capability is checked.
* The [tutorials](tutorials/TUTORIAL.md) take a first job from the files to a simulated run, and the [training plan](TRAINING_PLAN.md) says in what order to learn the rest.
