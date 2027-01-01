// =============================================================================
// EH3D-PHOENIX-PNP - src/main.rs
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
// GPL-3.0-or-later - see LICENSE
// =============================================================================
// EH3D-PHOENIX-PNP - command line.
// Copyright (C) 2026 JuanenRac (Electro Hobby 3D). GPL-3.0-or-later.
#![forbid(unsafe_code)]

/// `println!` and `print!` for every command: a reader that closes the output (`| head`) ends the writing, and the command goes on to the end instead of stopping in the middle of a board.
macro_rules! println {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}
macro_rules! print {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = write!(std::io::stdout(), $($arg)*);
    }};
}

mod cli_args;
mod cmd_drive;
mod cmd_extra;
mod cmd_fab;
mod cmd_flow;
mod cmd_import;
mod cmd_more;
mod cmd_nodes;
mod cmd_project;
mod cmd_queue;
mod cmd_rows;
mod cmd_server;
mod cmd_shop;
mod cmd_tools;
mod cmd_vis;
mod commands;

use cli_args::{finish, flag, num, switch};
use eh3d_phoenix_pnp::bom::normalize_value;
use eh3d_phoenix_pnp::config::MachineConfig;
use eh3d_phoenix_pnp::error::Lang;
use eh3d_phoenix_pnp::feeders::{assign, assign_side, Feeder};
use eh3d_phoenix_pnp::feeding::{self, FeederKind, FeederSpec};
use eh3d_phoenix_pnp::parts::{parse_all, Part, Side};
use eh3d_phoenix_pnp::plan::{plan, Settings};
use eh3d_phoenix_pnp::seen::Seen;
use std::env;
use std::fs;
use std::process::ExitCode;

const HELP: &str = "phoenix-pnp: pick and place assembly

  phoenix-pnp [gui [FILES...]]                 the window, with the files loaded (built with --features gui; run with no command it opens too)
  phoenix-pnp gui [FILES...] --shot OUT.png [--size WxH] [--theme phoenix|light|contrast] [--wait N] [--lang CODE] [--window TAB] [--steps N] [--open FILE] [--replace]   a picture of the window with the files loaded, on the tab TAB (job, parts, packages, feeders, panels, boards, loadsheet, machine, problems or log) after N steps of the simulated job (built with --features gui)
  phoenix-pnp project list|save|import|open|take|extract FILE.eh3d ...   the work kept in the branch pnp of an .eh3d project: save [--parts F] [--bom F] [--feeders F] [--config F]; import SOURCE --kind parts|bom|feeders [--format F] [--map M]; take BRANCH NAME [--kind K]; list [--json]; open [--into DIR]; extract BRANCH DIR; exits with 1 when something is out of date or wrong
  phoenix-pnp parts PARTS [--side top|bottom] [--config F] [--lang CODE]  the parts of a position file (KiCad .pos or CSV) in millimetres
  phoenix-pnp check PARTS FEEDERS [--config F] [--lang CODE] [--pick-offsets F] [--loose-seen F]   which parts have no feeder and which feeders will run out
  phoenix-pnp plan PARTS FEEDERS OUT.json [--nozzles 2] [--side top|bottom] [--board-width MM] [--origin-x MM] [--speed MM_S] [--partial] [--config F] [--lang CODE] [--pick-offsets F] [--loose-seen F]

  phoenix-pnp schedule PARTS FEEDERS OUT.json [OPTIONS] [--report-text F] [--gcode F] [--missing F] [--svg F] [--partial]
  phoenix-pnp preflight PARTS FEEDERS [OPTIONS]            the checks before a job, without writing anything
  phoenix-pnp simulate PARTS FEEDERS [OPTIONS] [--state F] [--steps N] [--report F] [--report-csv F] [--report-text F] [--report-html F] [--report-feeders F] [--nozzle-life F] [--vision F] [--vision-profiles F] [--recipe F] [--place-offsets F] [--hooks F] [--hooks-dry-run] [--journal F] [--pick-readings F] [--partial]
  phoenix-pnp loadsheet PARTS SLOTS OUT.csv [OPTIONS] [--feeders-out F] [--boards N]   the slot of each kind of part, with the parts that N boards need (1 by default)
  phoenix-pnp setup-sheet PARTS FEEDERS [OPTIONS] [--boards N] [--life F] [--out F]   what to load in which slot, the parts missing for N boards, the nozzle tips and how worn they are, the calibrations the job depends on and whether they are set, in the language of --lang; exits with 1 when parts are missing
  phoenix-pnp order-compare PARTS FEEDERS [OPTIONS]   the board planned with every order of the places and every way of changing the nozzle tips, side by side: batches, tip changes, travel and seconds, the fastest marked and what it would save over the configuration
  phoenix-pnp config-check FILE [--lang CODE]
  phoenix-pnp check-bottom PARTS [--config FILE] [--lang CODE]   the angle each rule of the bottom side (keep, mirror, half_turn) gives to the parts of the bottom side
  phoenix-pnp tables-check [--parts F] [--packages F] [--catalog F] [--feeders F] [--slots F] [--config F] [--lang CODE]   whether each table is valid, with the code and the row of an error
  phoenix-pnp recipe-check FILE [--config F] [--lang CODE]   whether a recipe is valid, with the code and the line of an error
  phoenix-pnp bom-check PARTS BOM [--config F] [--lang CODE]   whether the bill of materials and the table of parts agree (references, values, packages, quantities)
  phoenix-pnp camera-calibrate FILE [--config F] [--lang CODE]   the settings of the camera from sightings of a mark (px,py,x_mm,y_mm), with how well they fit
  phoenix-pnp camera-pattern FILE [--pitch MM] [--config F] [--lang CODE]   the size of a pixel and the bending of the lens from the points of a pattern on a grid (col,row,px,py), with how well they fit; exits with 1 when a point is over camera_pattern_max_residual_mm
  phoenix-pnp camera-combined FILE [--pitch MM] [--origin X,Y | --touch] [--config F] [--lang CODE]   the camera, the turn of the sheet and the bending of the lens from a pattern fixed to the bed while the head moves (head_x,head_y,col,row,px,py); off until camera_combined is on; --touch (or camera_combined_touch = on) takes the origin from a row origin,X,Y of the file; exits with 1 when a sighting is over camera_pattern_max_residual_mm
  phoenix-pnp package-gen [NAME...] [--from PARTS] [--out F] [--config F] [--lang CODE]   the rows of a table of packages (height, tape, body) for packages named by their standard (0603, R0805, SOT-23, SOIC-8, TSSOP-14, QFN-32-5x5, LQFP-48...) and for those of a position file; exits with 1 when a name is not known
  phoenix-pnp package-kicad PATH... [--height MM] [--out F] [--config F] [--lang CODE]   the rows of a table of packages (body, tape, height) from footprint files of KiCad (.kicad_mod, or a folder of them): the body is the drawing on the fabrication layer; the height is that of the package when its name is a known one, or --height; exits with 1 when a footprint is not understood
  phoenix-pnp place-learn READINGS --state F [--feeders] [--residual] [--dry-run] [--config F] [--lang CODE]   learns the mean offset of the placement of each package from readings (package,dx_mm,dy_mm), leaving the strays out and holding it within place_learn_cap_mm; off until place_learn is on; --show and --forget PACKAGE read and trim the file
  phoenix-pnp job-export PARTS FEEDERS OUT [OPTIONS] [--state F] [--partial]   the plan and where the job is (the saved state of simulate, if given) in one JSON file for other programs
  phoenix-pnp aside-sheet PARTS FEEDERS --state F [--pending] [--out F] [OPTIONS]   the parts that a person has to place by hand after the job of a saved state: the ones put aside and left out (and with --pending the ones not placed yet), sorted by value and package, with why; exits with 1 when there are any
  phoenix-pnp feeder-slots PARTS FEEDERS [--max-plans N] [--out F] [OPTIONS]   looks for the places of the feeders that make the plan fastest, by swapping the places of two feeders of the same kind (tape, tube or bulk) while that saves time (at most N plans, 5000 by default); --out writes the table of feeders with the new places and slot names; exits with 1 when a better way to stand them exists
  phoenix-pnp simulate-runs PARTS FEEDERS [--runs N] [--seed S] [--out F] [OPTIONS] [--partial]   runs the job N times (20 by default) on the simulated machine, each time from another seed (S, S+1, ...; the sim_seed of the settings by default), and says how many runs placed every part, how many an error stopped (and which), the parts put aside and the times; --out writes a row for each run; exits with 1 when a run did not place every part
  phoenix-pnp reel-runway PARTS FEEDERS [--boards N] [--out F] [OPTIONS] [--partial]   how many whole boards each reel of the feeders that are switched on lasts, with the parts left over after them, the reel that runs out first marked; --out writes the table; exits with 1 when a reel lasts fewer than N boards (1 by default)
  phoenix-pnp nozzle-compare PARTS FEEDERS [--max N] [--out F] [OPTIONS]   the board planned with one nozzle on the head, then two, up to N (6 by default), side by side: batches, tip changes, travel and seconds, the fastest marked and what each nozzle takes off the one before; the heads of the settings are left out; --out writes the table; exits with 1 when no number of nozzles gives a plan
  phoenix-pnp simulate-hotspots PARTS FEEDERS [--runs N] [--seed S] [--out F] [OPTIONS] [--partial]   runs the job N times on the simulated machine (simulate_runs_count of the settings by default), each time from another seed, and says for each feeder the picks that failed, the runs in which it was switched off and the parts put aside, the worst first; --out writes a row for each feeder; exits with 1 when a feeder gave trouble
  phoenix-pnp queue-changeover QUEUE [--out F] [--config F] [--lang CODE]   what has to be changed on the feeders between the jobs of the queue that are still to be made: the reels to change or put in, the ones that may stay and how many stay as they are; --out writes a row for each feeder; exits with 1 when a reel has to be changed
  phoenix-pnp camera-shots LONG_MM SHORT_MM [--vision F] [--config F] [--lang CODE]   the pictures needed to see a part bigger than the camera (the picture of the vision settings, neighbours sharing shot_overlap_pct) and where each one is from the middle of the part; exits with 1 when more than shot_max are needed
  phoenix-pnp camera-selftest [--points N] [--noise PX] [--field PX] [--seed S] [--tol MM] [--out F] [--config F] [--lang CODE]   makes up the camera of the settings, looks at a mark in places chosen by chance from the seed, fits the camera as camera-calibrate does and says how far the one found is from the one made up; --out writes the sightings for camera-calibrate; exits with 1 when the error is over MM (0.05 by default)
  phoenix-pnp machine-template [NAME] [--out F]   with no name, the starting points for the settings of a machine (desktop-1, desktop-2, dual-head, production-4, simulation, server, full); with one, its settings, printed or written to --out
  phoenix-pnp lot-trace PARTS FEEDERS LOTS [--serial S] [--out F] [--config F] [--lang CODE]   the lot of the reel each placed part came from, from a table feeder,lot[,reel][,date_code][,supplier] of what is in the feeders; --out writes a row for each part, with --serial as the board; exits with 1 when a part has no feeder or a feeder that gives parts has no lot
  phoenix-pnp export-assembler PARTS [--format cpl|kicad-pos|generic] [--side all|top|bottom] [--unit mm|inch] [--out F] [--config F] [--lang CODE]   the parts in the shape that an assembler or another program asks for
  phoenix-pnp split-job PARTS FEEDERS --machines N [--out F] [--config F] [--lang CODE]   whole feeders given to N machines so that each has about the same work (the time of a pick and a placement); --out writes a row for each part; exits with 1 when a part has no feeder
  phoenix-pnp failure-odds PARTS FEEDERS [--rules F] [--min-ok PERCENT] [--out F] [--config F] [--lang CODE]   the chance that a board goes through with no part in error, from the chances of failure and the retries of the settings (by package, of a file of rules pattern,feed_retries,pick_retries,place_retries); exits with 1 when it is under PERCENT (0 by default: never)
  phoenix-pnp pos-transform PARTS [--rotate DEG] [--flip] [--shift X,Y] [--zero] [--format cpl|kicad-pos|generic] [--unit mm|inch] [--out F] [--config F] [--lang CODE]   the whole table turned counter-clockwise about the origin, flipped left to right (the sides swap), moved, and with --zero moved so that its lowest left corner is the origin
  phoenix-pnp nozzle-zcal [FILE | --simulate] [--nozzles N] [--probes N] [--noise MM] [--spread MM] [--seed S] [--tol MM] [--out F] [--readings-out F] [--profile-lines PROFILE] [--config F] [--lang CODE]   the height of every nozzle tip from probings of the bed (nozzle,z_mm) or from made-up ones: its mean, how much the probings differ, its offset from the mean of the tips and its correction, and the tips that are out of line, noisy or probed once; exits with 1 when a tip needs a look; --profile-lines prints the nozzle_offset lines of the driver profile with the height of each tip
  phoenix-pnp panel-fids PANEL [--x-out P2,P5] [--min-sep MM] [--out F] [--config F] [--lang CODE]   the marks of every board of a panel in the coordinates of the panel, and the boards that cannot be aligned by their own marks (none, one, or the farthest two too close); exits with 1 when a board cannot
  phoenix-pnp tape-steps PARTS FEEDERS [--out F] [OPTIONS] [--partial]   the tapes checked at every step of the plan: which part of the reel each pick is, the parts left, the pick place, the advance of a strip against its pitch, and the steps that are low, last, empty, off pitch or out of reach; exits with 1 when a step is a fault
  phoenix-pnp shift-oee PARTS FEEDERS [--runs N] [--seed S] [--shift MINUTES] [--reel-change SECONDS] [--min-oee PERCENT] [--out F] [OPTIONS] [--partial]   the effectiveness of a shift on the simulated machine: availability (less the changes of reels), performance (ideal time against the runs) and quality (runs that placed every part), and the boards that fit; exits with 1 when under PERCENT
  phoenix-pnp import-assembler FILE [--format cpl|kicad-pos|generic] [--unit mm|inch] [--out F] [--config F] [--lang CODE]   reads a position file of an assembler or of another program (Mid X, Center-X(mm), Top, TopLayer, 12.5mm, 490mil) and gives the parts in millimetres in a shape every command reads
  phoenix-pnp bom-merge FILE[:BOARDS]... [--max-rows N] [--out F] [--config F] [--lang CODE]   the bills of materials of several boards added up into one list to buy, each for the number of boards wanted, with the parts that are the same joined and the bill each is for
  phoenix-pnp job-fingerprint FILE... [--config F] [--lang CODE]   the SHA-256 of each table, read with the line endings and the spaces at the end of a line made alike (the same table saved on Windows and on Linux has the same fingerprint), and one for the set
  phoenix-pnp serial-sign PARTS FEEDERS --serial S [--lots F] [--prev SIG] [--key-file F] [--out F] [--partial] [--config F] [--lang CODE]   the record of one board by its serial: the fingerprints of its tables, each placed reference with its feeder and lot, and a signature (SHA-256, or HMAC-SHA-256 with the key of a file); --prev chains the records of a run
  phoenix-pnp serial-verify FILE [--key-file F] [--prev SIG] [--config F] [--lang CODE]   reads a record that serial-sign wrote and says whether it is whole (the shape, the counts and the signature); exits with 1 when it is not
  phoenix-pnp shift-plan PARTS FEEDERS [--boards N] [--shift MINUTES] [--reel-change SECONDS] [--out F] [OPTIONS] [--partial]   the shift board by board: at which board and which minute a reel has to be changed, how many boards the shift holds, the time the changes take and the boards an hour
  phoenix-pnp head-split PARTS FEEDERS [--heads N] [--out F] [--config F] [--lang CODE]   a machine with N heads (up to 8) on the same feeders: the board cut into bands against whole feeders to a head, how long each head works and waits, and when the board is done
  phoenix-pnp footprint-check PARTS [--packages F] [--catalog F] [--out F] [--config F] [--lang CODE]   how each package of the board stands against the table of packages: known, an alias of a row, made from its name, a mistake away from a row, or unknown; exits with 1 when one needs a look
  phoenix-pnp reject-report PARTS FEEDERS REJECTS [--boards N] [--max-rate PERCENT] [--out F] [--config F] [--lang CODE]   the rejected parts of a run (reference,reason[,board]) by reason in the order of a Pareto chart, by package, by feeder and by reference; exits with 1 when a reference is rejected on --max-rate per cent of the boards or more
  phoenix-pnp retry-policy PARTS FEEDERS RULES [--out F] [--config F] [--lang CODE]   the retries that rules on a reference, a value, a package or a feeder give each part (the first that fits wins) and the chance of a good board; exits with 1 when a rule fits no part or never acts
  phoenix-pnp clearance PARTS --packages F [--catalog F] [--min MM] [--out F] [--config F] [--lang CODE]   the pairs of parts on one side whose bodies are nearer than --min (clearance_min_mm) or overlap; exits with 1 when there is one
  phoenix-pnp bom-cost BOM PRICES [--boards N] [--spare PERCENT] [--currency TEXT] [--max-rows N] [--out F] [--config F] [--lang CODE]   what the run costs from a table of prices with price breaks (part_number|value[,package],price[,qty_from]); exits with 1 when a part has no price
  phoenix-pnp lot-age PARTS FEEDERS LOTS --week YYWW [--max-weeks N] [--out F] [--config F] [--lang CODE]   how old the lot in each feeder is, from its date code, against the week given and lot_max_weeks; exits with 1 when a lot is old or has no readable code
  phoenix-pnp export-fab PARTS [--bom BOM] [--side all|top|bottom] [--mount] [--dnp-mode column|omit] [--cpl-out F] [--bom-out F] [--config F] [--lang CODE]   the placement list (designator, Mid X, Mid Y, Layer, Rotation; one part on each line, surface and through-hole, the parts not to be mounted marked in the column fab_dnp_column) and the bill of materials (MPN, designators, quantity, description, footprint) that board assembly houses ask for
  phoenix-pnp fab-check FILE [--config F] [--lang CODE]   what an assembly house would refuse in a placement list: a list or a range in a designator cell, a designator twice, a layer that is not Top or Bottom, a place that is not a number; exits with 1 when there is a line
  phoenix-pnp convert-cpl FILE [--from kicad|altium|eagle|jlcpcb|generic] [--to jlcpcb|cpl|kicad-pos|generic] [--origin X,Y] [--flip-y] [--cw] [--rot-offset DEG] [--bottom keep|mirror|half_turn] [--out F] [--config F] [--lang CODE]   a position file of KiCad, Altium, EAGLE or an assembly house brought to another origin, Y direction and way of counting the rotation (the settings cpl_*)
  phoenix-pnp ipc-name NAME... [--density L|N|M] | --make FAMILY [--pitch MM] [--span MM] [--length MM] [--width MM] [--height MM] [--pins N] [--config F] [--lang CODE]   names of footprints by the convention of IPC-7351B: a name taken apart, a chip package of the table (R_0603) in that convention, or a name made from the sizes
  phoenix-pnp footprint-find QUERY... [--packages F] [--catalog F] [--limit N] [--distance N] [--config F] [--lang CODE]   the names of the table of packages that are the query, another name for the same footprint (R_0603, Resistor_SMD:R_0603_1608Metric, RESC1608X55N), hold its words or are a few letters away; exits with 1 when a query finds nothing
  phoenix-pnp driver-check PROFILE [--config F] [--lang CODE]   reads a profile of a G-code driver (Marlin by serial line, Klipper by Moonraker) and says what it holds; every value is checked against its range and nothing is sent anywhere
  phoenix-pnp wiring-sheet PROFILE [--out F] [--svg F] [--config F] [--lang CODE]   what is to be connected to which pin of the controller (the axes, the pump, the blow-off valve, any valve) and whether the line that makes the machine safe lets each one go, read from a driver profile; --out writes the table, --svg a drawing of the pneumatics; exits with 1 when a pin cannot be read, a pump or a blow-off valve is missing or two actuators share a pin
  phoenix-pnp driver-test PROFILE TRANSCRIPT [--config F] [--lang CODE]   plays recorded answers of a controller (expected | line) against the patterns of a profile and names the lines it reads differently; exits with 1 when there is one
  phoenix-pnp driver-run PARTS FEEDERS PROFILE [--side top|bottom] [--board-width MM] [--origin-x MM] [--fault error@N|silent@N|halt@N|busy@N|offset@MM|slow@F|jitter@MM|strict] [--seed S] [--stop-after N|--emergency-after N] [--script-out F] [--log-out F] [--partial] (--packages F | --catalog F, one of the two, with a row) [--lots F] [--local-marks F --local-measured F] [--config F] [--lang CODE]   plans the board and sends it, as the lines of the profile, to a SIMULATED controller with the timeouts, retries and stop of the profile; no port is opened; --stop-after presses the stop button (the line quick_stop of the profile, M410, then safe_stop; Klipper has no such line, so there emergency_stop is sent and Klipper has to be restarted) and --emergency-after the emergency button (emergency_stop, M112: the board has to be reset) once N lines have been sent; the job is refused before it starts when a part does not fit under z_travel_mm (Z from the bed, with board_thickness_mm and z_clearance_mm) or the head would hit a part already placed (PHOENIX-PNP-061, 062) or z_pick_mm or z_place_mm is further than z_contact_tolerance_mm from where the nozzle touches the part (063, 064); nor is it started when a feeder is short of parts or holds none of a kind (065, 066), a part has no footprint (067), an angle is not valid (068), the order of the placements is not the board (069) or, with --lots, a feeder has no lot (070); all of it ends with 1 and nothing is sent or written
  phoenix-pnp safety-replay EVENTS [--profile F] [--config F] [--lang CODE]   replays events (success, retry, timeout, error, mismatch, vacuum, limit, ack) against the rules that only slow the machine down after a trouble; exits with 1 when it ends held or stopped
  phoenix-pnp homing-repeat PROFILE [--runs N] [--seed S] [--jitter MM] [--max-spread MM] [--config F] [--lang CODE]   homes a simulated machine N times and says how far apart the places it lands at are; exits with 1 over the limit
  phoenix-pnp bringup PROFILE [--fault ...] [--seed S] [--config F] [--lang CODE]   the steps of a first start on a simulated controller (connect, home, position, each actuator, a square) with PASS or FAIL for each; exits with 1 on a FAIL
  phoenix-pnp import-openpnp [--machine F] [--packages F] [--parts F] [--out-dir D] [--require-all] [--config F] [--lang CODE]   reads, and never writes to, the configuration files of OpenPnP (the machine with its feeders, the packages, the parts) into the tables of this program with the units in millimetres; every field it cannot map is told with its file and line; exits with 1 when a row could not be read
  phoenix-pnp assist PARTS [--feeders F] [--order reel|reference] [--process pnp|manual|FILE] [--answers F] [--resume F] [--out F] [--config F] [--lang CODE]   the guided manual mode: the parts of the board one after the other (a reel at a time), where each goes and how it is turned; with --process the walk goes phase by phase (load, place a side, oven, solder, inspect: a file of `phase = NAME | task, task` lines or one of the two presets) and the tasks that are not placing wait for `done`; the person types the reference when it is placed (skip, back, quit); writes a checklist; no machine is involved
  phoenix-pnp align-iterate [--error X,Y] [--noise MM] [--scale K] [--seed S] [--blind N] [--max-step MM] [--tolerance MM] [--iterations N] [--gain G] [--config F] [--lang CODE]   looks, moves a part of what it saw and looks again against a camera that is made up, with a cap on every step; exits with 1 when the head does not align
  phoenix-pnp vacuum-calibrate READINGS [--out F] [--config F] [--lang CODE]   the thresholds of the vacuum (vacuum_pick_min_kpa, vacuum_release_max_kpa) from readings state,kpa (free, held, released), a margin inside the gap; exits with 1 when the readings overlap
  phoenix-pnp test-board-gen grid|mixed|dense|fine PARTS_OUT FEEDERS_OUT [--seed S] [--count N] [--pitch MM] [--print] [--panel SPEC_OUT --parts-b FILE] [--config F] [--lang CODE]   a board made up from a seed (the same seed gives the same bytes) with its feeders, to compare machines and settings; --panel also writes a panel of two designs in two variants
  phoenix-pnp dfm-check PARTS FEATURES [--packages F] [--catalog F] [--out F] [--config F] [--lang CODE]   the checks of the board for assembly (pads, spaces, holes in pads, tracks in the middle of a pad, fiducials, tooling holes, tabs) against the settings dfm_*, in the eight languages; exits with 1 on a warning or an error
  phoenix-pnp stencil-apertures FEATURES [--out F] [--config F] [--lang CODE]   (--out F.csv writes F_top.csv and F_bottom.csv, the bottom one mirrored in X) the openings of the paste stencil for the pads of a table of features (reduced, the thermal pads split into windows) and the warnings (thickness, reduction, cover, web, area ratio) against the settings stencil_*; exits with 1 on a warning
  phoenix-pnp gerber-paste LAYER [--mirror] [--offset X,Y] [--order layer|nearest] [--strokes] [--parts FILE] [--svg FILE] [--out F] [--config F] [--lang CODE]   the openings of the paste layer of a Gerber file, with their shapes (with --strokes, the straight lines drawn with a round aperture are openings too), areas and thin ones, and, with paste_dispenser = yes, the pulses of the generic dispenser for them (simulated, nothing is sent to a machine); --mirror and --offset put them in the frame of the machine; --parts compares the components the layer names with a position file and exits with 1 when they differ; --svg draws the openings
  phoenix-pnp reel-code FILE [--expect PART] [--config F] [--lang CODE]   the fields of the code of a reel, from the text a decoder gave or (built with the feature reel-image) from a PNG or PGM picture of it; exits with 1 when the code does not name the expected part
  phoenix-pnp sim-busy JOURNAL [--out F] [--config F] [--lang CODE]   how busy each nozzle and feeder was in a simulated job and where the machine waited, from the journal of simulate --journal; exits with 1 when a step did not end well
  phoenix-pnp sim-tower JOURNAL [--out F] [--config F] [--lang CODE]   the light a signal tower would show at each second of a simulated job (red on a failure, yellow on a slow step or a wait, green otherwise); exits with 1 when the tower was red
  phoenix-pnp server-discover [--sim] [--config F] [--lang CODE]   looks for servers on the local network (needs server_mdns = on and a build with --features mdns)
  phoenix-pnp server-request PARTS FEEDERS --out DIR [--offset X,Y] [--partial] [--side top|bottom] [--board-width MM] [--origin-x MM] [--packages F] [--catalog F] [--config F] [--lang CODE]   writes the requests that server-send would make, feeders.json and place.json, for other programs
  phoenix-pnp server-send PARTS FEEDERS [--offset X,Y] [--keep-feeders] [--start] [--follow] [--timeout S] [--sim] [--partial] [--dry-run] [--load-feeders] [--side top|bottom] [--board-width MM] [--origin-x MM] [--packages F] [--catalog F] [--config F] [--lang CODE]   with mode = server, puts the table of feeders on the machine of the EH3D server (unless --keep-feeders), prepares the placements as a job and, with --start or --follow, starts it; --follow reads the job until it is over; --dry-run asks the server to go through the job without taking a part off a feeder; --sim does it all against a server in memory; the parts no feeder holds are told; exits with 1 when the job did not end done
  phoenix-pnp server-status [JOB] [--config F] [--lang CODE]   the machine of the server (its state and the feeders it holds) or, with a job id, how that job goes, the hash the server made of it and whether it is authorised
  phoenix-pnp server-job ID --authorize HASH|--start [--hash HASH]|--pause|--resume|--cancel [--config F] [--lang CODE]   tells a job of the server what to do and says how it stands; --authorize takes the hash of the server that server-status JOB shows and authorises nothing when the job is no longer that one (the token needs the scope jobs:authorize)
  phoenix-pnp server-feeders [list | set SLOT PART COUNT | clear SLOT] [--sim] [--out F] [--config F] [--lang CODE]   the feeders the machine of the server holds with where each is picked from and its calibration, or one slot declared, refilled or emptied at once with no job; exits with 1 when a feeder holds no parts
  phoenix-pnp server-process [list] | push PROCESS [--state F] [--name TEXT] [--job TEXT] [--id ID --revision N] | pull ID --out F [--state-out F] [--sim] [--config F] [--lang CODE]   the processes of boards the server keeps, so that several programs see the same phases: push keeps a preset or a process file with its saved state (over a kept one only with the revision that was read), pull writes them to new files; nothing is moved
  phoenix-pnp server-calibrate feeder|nozzle|camera TARGET [--offset X,Y] [--timeout S] [--sim] [--config F] [--lang CODE]   makes a calibration job on the machine of the server (the target of a feeder is its slot, up to 5 mm of offset on each axis), starts it and follows it; exits with 1 when it did not end done
  phoenix-pnp job-diff FIRST SECOND [--out F] [--config F] [--lang CODE]   what differs between two files of job-export, part by part (the feeder, the nozzle, the batch, the tip, where it is picked and placed, the turn, what became of it, the order) and in the plan as a whole; exits with 1 when the jobs differ
  phoenix-pnp job-import FILE [--csv F] [--config F] [--lang CODE]   reads and checks such a file and says what it holds; --csv writes the placements with their status as a table; exits with 1 when the file is not valid
  phoenix-pnp parts-diff FIRST SECOND [--tol MM] [--rot-tol DEG] [--out F] [--config F] [--lang CODE]   what changed between two tables of parts, part by part: added, removed, moved, turned, another value, another package or the other side; exits with 1 when they differ
  phoenix-pnp config-diff FIRST SECOND [--lang CODE]   the settings that two configuration files give differently, in what they mean (yes and on, 5 and 5.0 and a line that gives the default are the same); exits with 1 when the machines differ
  phoenix-pnp fw-config-diff FIRST SECOND [--lang CODE]   the values that two dumps of the configuration of a firmware (the answer to M503) give differently, as lines of G-code are read (80 and 80.00 are the same), and a warning to reset the EEPROM when the firmware is not the same in both; exits with 1 when the values differ
  phoenix-pnp toolpath-hash PARTS FEEDERS PROFILE [--side top|bottom] [--board-width MM] [--origin-x MM] [--partial] (--packages F | --catalog F, one of the two, with a row) [--lots F] [--local-marks F --local-measured F] [--expect HASH] [--script-out F] [--config F] [--lang CODE]   the lines that the driver profile writes for the whole job and their SHA-256 (lines_sha256); with --expect it exits with 1 when the lines are not the ones of that hash (the plan changed after it was seen); a local check of the lines of this program, never the hash that authorises a job of the server (see server-status JOB)
  phoenix-pnp height-map GRID [--parts PARTS] [--zero X,Y] [--out F] [--config F] [--lang CODE]   a grid of measured heights of a board (x_mm,y_mm,z_mm): how much it bends and, with --parts, how much the height of each placement changes (bilinear, against the zero at the lowest corner or at --zero); --out writes the table; exits with 1 when the board bends more than heightmap_max_warp_mm or a part is outside the grid
  phoenix-pnp equivalents PARTS FEEDERS GROUPS [--out F] [--config F] [--lang CODE]   for the parts that no feeder holds, the feeder that holds an equivalent part (GROUPS is a table group,value,package) and has parts left, how many reels that saves; --out writes the table of parts with the swaps made; exits with 1 when a part still has no feeder
  phoenix-pnp drag-plan FEEDERS [--out F] [--config F] [--lang CODE]   for each strip of the table of feeders, the stroke of a drag feeder (a whole number of sprocket holes and of pockets), the picks that one stroke serves and the strokes the tape takes; --out writes the table; exits with 1 when a strip cannot be dragged
  phoenix-pnp machine-sheet [--config F] [--lang CODE]   the specification sheet of the machine as the settings give it (table, machine, work area, smallest part tried, greatest speed); what nobody measured says so and no figure is made up
  phoenix-pnp board-stats PARTS [--near MM] [--limit N] [--config F] [--lang CODE]   what a table of parts holds (the sides, the kinds, each package, the box of the centres) and, with --near, the pairs of parts of one side whose centres are closer than MM; exits with 1 when it finds a pair
  phoenix-pnp queue-stock QUEUE [--out F] [--config F] [--lang CODE]   whether the feeders hold enough parts for all the jobs of the queue that are still to be made, one after the other, and the job in which each reel that falls short runs out; exits with 1 when one does
  phoenix-pnp feeder-deplete FEEDERS --state F [--out F] [--config F] [--lang CODE]   the table of feeders as it stands after the job of a saved state: what is left in each feeder and the next place of each strip; exits with 1 when a feeder is low or empty
  phoenix-pnp table-revision FILE [--config F]   the revision of a table (16 hexadecimal digits of its content, whatever its line ends): a write that carries it, as feeder-refill --out F --revision TOKEN, replaces the file only if the file still has that revision
  phoenix-pnp feeder-return FEEDERS ID [--parts N] [--out F] [--revision TOKEN] [--config F] [--lang CODE]   the table of feeders after parts that were taken and not placed went back to their reel (1 unless --parts says more); the next cell of a tray and the next place of a strip move back with them
  phoenix-pnp variant-build PARTS RULES [--parts-out F] [--bom BOM --bom-out F] [--panel F] [--config F] [--lang CODE]   the table of parts (and the bill of materials) of a variant of a board after the rules of a table `action,match,field,value[,variant]` (dnp and fit leave parts out and bring them back, set gives another value or package; with --panel a rule with a variant is only for the units of the panel file that have it); exits with 1 when a rule matches no part
  phoenix-pnp feeder-refill FEEDERS REFILLS [--out F] [--revision TOKEN] [--config F] [--lang CODE]   the table of feeders after reels were changed: REFILLS is a table id,count[,x,y] with a row for each feeder that got a new reel (the count of the new reel and, for a strip, where its first part is); everything else in the table is kept
  phoenix-pnp queue-add QUEUE NAME SOURCE FEEDERS [--panel] [--boards N] [--side top|bottom] [--board-width MM] [--origin-x MM] [--config F] [--packages F] [--catalog F] [--relative] [--revision TOKEN]   puts a job (a table of parts, or a panel with --panel) at the end of a queue of jobs
  phoenix-pnp queue-status QUEUE [--check] [--config F]   the jobs of the queue and what became of each; --check plans the ones still to be made and exits with 1 when one cannot run now
  phoenix-pnp queue-confirm QUEUE NAME [--revision TOKEN]   records that the plan of the job, as it is now, was looked at and may be run (void when the files change)
  phoenix-pnp queue-edit QUEUE NAME skip|reset|revoke|remove|up|down|top|bottom [--revision TOKEN]   leaves a job out, puts it back to the start, takes its confirmation back, takes it out or moves it in the order (what is running or made keeps its place)
  phoenix-pnp queue-run QUEUE [--only NAME] [--config F]   makes the jobs one board at a time on the simulated machine, writing the queue after every board; a job whose plan was not confirmed is not run (queue_confirm)
  phoenix-pnp nozzle-calibrate FILE [--config F] [--lang CODE]   the runout of the nozzle tip from readings at several angles (angle_deg,x_mm,y_mm)
  phoenix-pnp bom-order BOM [--boards N] [--spare-percent P] [--spare-min N] [--parts PARTS] [--have FEEDERS] [--out F] [--config F] [--lang CODE]   the parts to buy for N boards, with a spare (less what the feeders already hold)
  phoenix-pnp bom-feeders BOM FEEDERS [--boards N] [--spare-percent P] [--parts PARTS] [--packages F] [--directions] [--out F] [--config F] [--lang CODE]   whether the feeders that are switched on hold what the bill of materials needs for N boards and, with --packages (also the table that import-openpnp writes), whether every package of the bill has a row; a line that has a direction and no rule of rotation for its package is warned about (`polarity_without_rotation = fail` in the settings makes it fail); --directions also sums up the lines that have a direction; exits with 1 when a line is short, has no feeder or has no package
  phoenix-pnp stock PARTS FEEDERS [--boards N] [--side top|bottom] [--out F] [--config F] [--lang CODE]   whether the feeders hold enough parts for N boards, kind by kind; exits with 1 when some fall short
  phoenix-pnp nozzle-life FILE [--warn N] [--reset TIP] [--config F] [--lang CODE]   the parts each nozzle tip has placed (a file kept beside the configuration); exits with 1 when a tip is at or over the warning level
  phoenix-pnp feeder-teach strip|tray [places and counts] | --measures FILE [--lang CODE]   the pitch and the angle of a strip or a tray from places measured on the machine
  phoenix-pnp panelize BOARD --cols N --rows N --pitch-x MM --pitch-y MM [--rotation DEG] [--fiducials MM] [--board-size W,H] [--x-out P2,P5] [--out F] [--lang CODE]   a panel file for a grid of copies of one board
  phoenix-pnp slot-bank TABLE [--tape MM] [--event ID=EVENT]... [--out F] [--revision TOKEN] [--config F] [--lang CODE]   the banks of feeders: the slots each feeder takes, which are free, depleted or jammed, and where a tape of MM millimetres fits; --event applies load, exhaust, jam, clear, reload or remove to a feeder, and --out F --revision TOKEN (as table-revision gives it) replaces the table only while it is as it was read; exits with 1 when a feeder is depleted or jammed
  phoenix-pnp panel-compose SPEC [--clearance MM] [--out F] [--config F] [--lang CODE]   checks a panel of boards put and turned on a sheet with rails (inside the rails, no overlap, a least distance) and writes the panel file; exits with 1 and writes nothing when it does not fit
  phoenix-pnp node-sim [--steps N] [--seed S] [--silence PM] [--unauthorized PM] [--interlock PM] [--pause-ms N] [--second-link] [--order-ms N] [--watch-ms N] [--stop-at-step N] [--dispense] [--config F]   a job on a head node and a feeder node that are made up, with faults drawn from the seed (per thousand requests); --pause-ms is the time between two steps, so a pause longer than the watch of a node leaves it safe; the last lines say the watches the nodes gave; exits with 1 when the link was held
  phoenix-pnp node-order head status|stop|pick N|place N|z N MM [--confirm] [--config F] [--lang CODE]
  phoenix-pnp node-order feeder status|stop|advance SLOT [COUNT] [--confirm] [--config F] [--lang CODE]   one order to a real node (node_head_address, node_feeder_address and their tokens), on a second link while it is waited for; a line on the input (Enter) stops the node; status and stop are always sent, the others only with node_orders = on and --confirm, and without --confirm the order is only said
  phoenix-pnp node-job PARTS FEEDERS PROFILE [--side top|bottom] [--board-width MM] [--origin-x MM] [--partial] (--packages F | --catalog F) [--lots F] [--slot FEEDER=N] [--confirm] [--config F] [--lang CODE]   the orders of the nodes of a whole job: for each batch of the plan the feeders advance and each nozzle picks, then each nozzle places; NO AXIS IS MOVED (a bench run); it stops at the first order that fails and when a line is written on the input; without --confirm only the list of orders is printed, and node_orders must be on to send it
  phoenix-pnp part-inspect READINGS [--sizes F] [--packages F] [--out F] [--config F] [--lang CODE]   the parts on the nozzle (ref,package,long_mm,short_mm,dx_mm,dy_mm,rot_deg) against the sizes of their packages (a table of sizes, or the columns body_long_mm and body_short_mm of a table of packages)
  phoenix-pnp fiducial-check DESIGN MEASURED [--table-out F] [--config F] [--lang CODE]   the turn, scale, shear and shift that the measured marks (id,x,y) put on the panel, against the limits; --table-out writes the residual of every mark
  phoenix-pnp local-fids POSITIONS MARKS MEASURED [--out F] [--config F] [--lang CODE]   corrects the place of each part that has marks of its own (MARKS: reference,id,x,y; MEASURED: id,x,y; top side only); exits with 1 and writes nothing when a part would move or turn more than the settings allow
  phoenix-pnp vision-readings PARTS [--sizes F] [--packages F] [--vision F] [--seed N] [--spread MM] [--turn DEG] [--wrong-every N] [--out F] [--config F] [--lang CODE]   the readings that a simulated camera (with the noise, blur and failures of the vision settings) gives of the parts of a position file, in the file that part-inspect reads
  phoenix-pnp vision-marks DESIGN [--shift X,Y] [--turn DEG] [--scale S] [--dot MM] [--vision F] [--seed N] [--out F] [--config F] [--lang CODE]   the measured places of the marks of a panel that lies as said, as a simulated camera reads them, in the file that fiducial-check reads
  phoenix-pnp feeder-check FEEDERS [--packages F] [--catalog F] [--config F] [--lang CODE]   whether the table of feeders agrees with itself (slots, pitches, cells, places that clash or are out of reach)
  phoenix-pnp polarity-sheet PARTS [--side top|bottom] [--out F] [--config F] [--lang CODE]   the parts that have a direction, with their place and turn, as a CSV for the look after a job
  phoenix-pnp import-centroid FILE [--format auto|csv|eagle|kicad-pos] [--map F] [--dnp R1-R5,C7] [--out F] [--revision TOKEN] [--config F] [--lang CODE]   a position file of a CAD program as the table of parts
  phoenix-pnp vision-test [--vision F] [--profiles F --package P [--value V]] [--loose N [--feeder ID --seen-out F] | --composite [--margin MM] | --tape-holes N [--pitch MM] | --changer 0101] [--size WxH] [--part LxS] [--mm-per-px MM] [--dx MM] [--dy MM] [--turn DEG] [--noise N] [--seed N] [--lang CODE]   measures the picture of a part made in memory and prints the error; --profiles takes the settings of that part; --loose draws N loose parts and says which can be picked (--seen-out F writes those of the feeder ID as --loose-seen reads them); --composite measures a part bigger than the picture from several pictures joined; --tape-holes reads the pitch of a tape; --changer reads which places of a nozzle changer hold a nozzle (all made in memory)

OPTIONS of schedule, preflight, simulate, loadsheet and setup-sheet: --config FILE (the machine settings), --packages FILE and --catalog FILE (the tables of packages and parts), --panel FILE (a panel in place of
PARTS), --dnp R1,R2 (references to leave out as not to be mounted; a column dnp, fitted or populate in a CSV does the same), --fiducials FILE (with --panel: the measured places of the fiducials, a CSV id,x,y; an id is a mark of the panel, or board/reference for a part that is a mark of its board, such as A/FID1), --x-out A,B/C (with --panel: boards or panels of the panel to leave out as bad; a child with x_out set to true in the panel file is left out too), --side top|bottom, --board-width MM, --origin-x MM, --nozzles N, --speed MM_S, --order NAME and --lang CODE (the language of the error messages: en es de fr it ja zh pt). schedule and
simulate use the whole configuration (ranks, nozzle tips, the limits of the nozzle, the time of the moves) and print the checks before the job; they stop on an error unless --partial is given.
In simulate, schedule, preflight, job-export and the other commands that share their options, and in check, plan, driver-run and toolpath-hash, --pick-offsets F moves the pick of each feeder by what `place-learn --feeders` learned (place_learn_apply = on; the server keeps its own calibration of its feeders and its hash does not know this one). --loose-seen F (feeder,dx_mm,dy_mm,rot_deg, one row for each loose part that was found) sends each pick of a bulk feeder to the next part, with the nozzle at its angle, and the feeder holds no more than were found. A tray may name cells that are never used in a column skip (column:row from 1).
With local_fid_apply = on, --local-marks F (reference,id,x,y) and --local-measured F (id,x,y) correct the parts by the marks next to them, in these commands and in driver-run and toolpath-hash: top side only, not with --panel; when the marks of any part are not believed nothing is placed and the exit code is 1.
simulate runs the plan on a simulated machine; --journal FILE writes one row for every step (the part, the feeder, the nozzle, the second of the clock, how long it took and how it ended; a file that exists is never written over); --vision FILE gives the steps of the vision pipeline (the settings vision = pipeline and align = on make the simulated camera measure a picture of each part); --recipe FILE gives the recipe of the job (the steps it goes through and the parameters by package, feeder and tip; a recipe with the align step and without it turns that step on and off). With --state the job is saved when it stops (after N steps, or on an error) and resumed from that file the next time. --report-text writes the work report as text in the language of --lang, --report-html the same as a page that holds everything it shows (a file that exists is never written over), --report-csv and --report with the sections of the report after the statistics. --report-feeders writes the picks of each feeder as a CSV (planned and made, failures, the share of failures; a feeder over feeder_fail_percent is marked and named in the output).

import-centroid reads a centroid CSV (--map FILE names its columns, see examples/centroid.map), the text of positions of EAGLE or the .pos of KiCad (--format auto tells them apart) and writes the table of parts ref,val,package,x,y,rot,side,dnp in millimetres to --out (a file that exists is never written over) or to the standard output; --dnp marks references and ranges (R1-R5) as not to be mounted. The settings import_unit and import_bottom_mirror_width_mm of the configuration say what a file that gives no unit holds and whether the X of the bottom side is mirrored.

FEEDERS is a CSV with the header id,value,package,x,y,count. plan refuses to write when a part has no feeder or a feeder runs out, unless --partial is given
(then only the parts that can be placed are in the plan). The bottom side needs --board-width to be mirrored, about the middle of a board that starts at X 0 (--origin-x MM says where its left edge is).

`phoenix-pnp help COMMAND` (or `COMMAND --help`) shows the lines of one command.

Examples (each one is run by a test, from the folder of the repository):
  example: phoenix-pnp parts examples/board.pos
  example: phoenix-pnp check examples/board.pos examples/feeders.csv
  example: phoenix-pnp board-stats examples/board.pos
  example: phoenix-pnp fw-config-diff examples/firmware_old.txt examples/firmware_old.txt
  example: phoenix-pnp machine-sheet --config examples/machine.cfg
  example: phoenix-pnp fw-config-diff examples/klipper_old.cfg examples/klipper_old.cfg
  example: phoenix-pnp toolpath-hash examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
  example: phoenix-pnp height-map examples/height_grid.csv --parts examples/board.pos --zero 0,0
  example: phoenix-pnp equivalents examples/board_equiv.pos examples/feeders_drag.csv examples/equivalents.csv
  example: phoenix-pnp drag-plan examples/feeders_drag.csv
  example: phoenix-pnp slot-bank examples/slot_bank.csv --tape 8
  example: phoenix-pnp panel-compose examples/panel_compose.json
  example: phoenix-pnp wiring-sheet examples/driver_marlin.cfg
  example: phoenix-pnp node-sim --seed 7 --steps 10
Exit codes: 0 when all is well, 1 when a check of the command is not passed (the result is not what was asked, or the table or the plan is not valid) or the command could not be run (a file that is not there or cannot be read), 2 when the command line is used wrongly (a command or an option that does not exist, a value or an argument that is missing). The message says which check failed; the code does not.";

fn read(path: &str) -> Result<String, String> {
    commands::read_text(path, MachineConfig::default().max_file_bytes)
}

/// The parts to mount of a position file, read with the columns and words of the settings. The ones a column of mounting leaves out are named on the error output, so that nobody
/// looks for them in vain.
fn read_parts(path: &str, cfg: &MachineConfig, lang: Lang) -> Result<Vec<Part>, String> {
    let text = commands::read_text(path, cfg.max_file_bytes)?;
    let parsed = parse_all(&text, &cfg.profile)?;
    cmd_flow::say_left_out(&parsed.dnp, lang);
    Ok(parsed.parts)
}

/// The feeders of `check` and `plan`, from a table with any of the columns the other commands write. A feeder that is switched off is left out and the ones of higher priority come
/// first. `plan` picks each feeder at one place, so it refuses a strip or a tray that holds a part of the side it plans.
fn feeders_of(
    text: &str,
    parts: &[Part],
    planned: Option<Side>,
    seen: &Seen,
) -> Result<Vec<FeederSpec>, String> {
    let mut specs = feeding::from_csv(text).map_err(|e| e.to_string())?;
    specs.retain(|f| f.enabled);
    seen.move_picks(&mut specs)?;
    specs.sort_by_key(|f| -f.priority);
    if let Some(side) = planned {
        let moving = specs.iter().find(|f| {
            matches!(f.kind, FeederKind::Strip { .. } | FeederKind::Tray { .. })
                && parts
                    .iter()
                    .any(|p| p.side == side && p.key() == f.base.key())
        });
        if let Some(f) = moving {
            return Err(format!(
                "the feeder {} is a {}, whose pick place moves: use schedule, which follows it",
                f.base.id,
                f.kind.name()
            ));
        }
    }
    Ok(specs)
}

/// What to add when a feeder holds the value of a part written another way (`4.7k` for `4k7`): the feeder is not used, the table has to say the same.
fn written_another_way(part: &Part, feeders: &[Feeder]) -> String {
    let package = part.package.trim();
    feeders
        .iter()
        .find(|f| {
            f.package.trim().eq_ignore_ascii_case(package)
                && normalize_value(&f.value) == normalize_value(&part.value)
        })
        .map_or(String::new(), |f| {
            format!(
                ": feeder {} holds {}, the same value written another way",
                f.id, f.value
            )
        })
}

/// Opens the window with the files named. Without the window in this build, no command shows the help and `gui` says why it cannot open.
#[cfg(feature = "gui")]
fn open_window(files: &[String]) -> Result<(), String> {
    let paths = eh3d_phoenix_pnp::gui::shot::parse_open_args(files)
        .map_err(|e| format!("{e} (see help)"))?;
    eh3d_phoenix_pnp::gui::window::run(&paths)
        .map_err(|e| format!("the window could not open: {e}"))
}

#[cfg(not(feature = "gui"))]
fn open_window(files: &[String]) -> Result<(), String> {
    if files.is_empty() {
        println!("{HELP}");
        return Ok(());
    }
    Err("this build has no window; build it with --features gui".into())
}

/// The names of the commands, as the help lists them.
fn command_names() -> impl Iterator<Item = &'static str> {
    HELP.lines()
        .filter_map(|l| l.strip_prefix("  phoenix-pnp "))
        .filter_map(|l| l.split_whitespace().next())
        .filter(|n| !n.starts_with('['))
}

/// The lines of the help of one command, with the lines of options that are shared when it takes them.
fn help_of(name: &str) -> Result<(), String> {
    let lines: Vec<&str> = HELP
        .lines()
        .filter(|l| {
            l.strip_prefix("  phoenix-pnp ")
                .is_some_and(|rest| rest.split_whitespace().next() == Some(name))
        })
        .collect();
    if lines.is_empty() {
        return Err(unknown_command(name));
    }
    for l in &lines {
        println!("{}", l.trim_start());
    }
    if lines.iter().any(|l| l.contains("[OPTIONS]")) {
        for l in HELP.lines().filter(|l| l.starts_with("OPTIONS of ")) {
            println!("\n{l}");
        }
    }
    Ok(())
}

/// The error of a command that does not exist, with the nearest name when one is close: a letter or two away, or the start of it.
fn unknown_command(name: &str) -> String {
    let near = command_names()
        .filter_map(|known| {
            let starts = name.len() >= 4 && known.starts_with(name);
            let away = eh3d_phoenix_pnp::footcheck::distance(name, known);
            (starts || away <= 2.min(name.len() / 3)).then_some((away, known))
        })
        .min();
    match near {
        Some((_, known)) => format!("{name}: unknown command (see help); did you mean {known}?"),
        None => format!("{name}: unknown command (see help)"),
    }
}

fn run(mut args: Vec<String>) -> Result<(), String> {
    if args.is_empty() {
        return open_window(&[]);
    }
    if args.len() == 1 && matches!(args[0].as_str(), "help" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let cmd = args.remove(0);
    // `help NAME` and `NAME --help` show the lines of that command only
    if matches!(cmd.as_str(), "help" | "--help" | "-h") {
        return help_of(&args[0]);
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        return help_of(&cmd);
    }
    match cmd.as_str() {
        "gui" => {
            if cfg!(feature = "gui") {
                open_window(&args)
            } else {
                Err("this build has no window; build it with --features gui".into())
            }
        }
        "parts" => {
            let side = match flag(&mut args, "--side")?.as_deref() {
                None => None,
                Some("top") => Some(Side::Top),
                Some("bottom") => Some(Side::Bottom),
                Some(other) => return Err(format!("--side '{other}' is not top or bottom")),
            };
            let (lang, cfg) = cmd_tools::language_and_config(&mut args)?;
            finish(&args, 1)?;
            let path = args.first().ok_or("parts needs a file")?;
            for p in read_parts(path, &cfg, lang)? {
                if side.is_some_and(|s| s != p.side) {
                    continue;
                }
                println!(
                    "{:<8} {:<14} {:<16} {:>9.3} {:>9.3} {:>6.1}  {:?}",
                    p.reference, p.value, p.package, p.x, p.y, p.rotation, p.side
                );
            }
            Ok(())
        }
        "check" | "plan" => {
            let mut s = Settings::default();
            if let Some(v) = flag(&mut args, "--nozzles")? {
                let n = num(&v, "--nozzles")?;
                if n.fract() != 0.0 || !(1.0..=6.0).contains(&n) {
                    return Err(format!("--nozzles {v} is not a whole number from 1 to 6"));
                }
                s.nozzles = n as usize;
            }
            if let Some(v) = flag(&mut args, "--speed")? {
                s.speed_mm_s = num(&v, "--speed")?;
            }
            if let Some(v) = flag(&mut args, "--board-width")? {
                s.board_width_mm = Some(num(&v, "--board-width")?);
            }
            if let Some(v) = flag(&mut args, "--side")? {
                s.side = match v.as_str() {
                    "top" => Side::Top,
                    "bottom" => Side::Bottom,
                    other => return Err(format!("--side '{other}' is not top or bottom")),
                };
            }
            if let Some(v) = flag(&mut args, "--origin-x")? {
                s.origin_x_mm = num(&v, "--origin-x")?;
            }
            let partial = switch(&mut args, "--partial");
            let (lang, cfg) = cmd_tools::language_and_config(&mut args)?;
            // what was seen of the feeders needs the settings that allow it
            let (seen, seen_files): (Seen, Vec<String>) =
                cmd_drive::job_seen(&mut args, &cfg, lang)?;
            if args.len() < 2 {
                return Err(format!("{cmd} needs the parts and the feeders"));
            }
            finish(&args, if cmd == "check" { 2 } else { 3 })?;
            let mut parts = read_parts(&args[0], &cfg, lang)?;
            cmd_flow::set_marks_aside(&mut parts, &cfg);
            let specs = feeders_of(
                &read(&args[1])?,
                &parts,
                (cmd == "plan").then_some(s.side),
                &seen,
            )?;
            let feeders: Vec<Feeder> = specs.iter().map(|f| f.base.clone()).collect();
            // a plan is for one side: the other side's parts neither need feeders nor use them up
            let a = if cmd == "plan" {
                assign_side(&parts, &feeders, Some(s.side))
            } else {
                assign(&parts, &feeders)
            };
            for r in &a.without_feeder {
                match parts.iter().find(|p| p.reference == *r) {
                    Some(p) => {
                        let hint = written_another_way(p, &feeders);
                        println!("no feeder for {r} ({}, {}){hint}", p.value, p.package);
                    }
                    None => println!("no feeder for {r}"),
                }
            }
            for (id, n) in &a.short {
                println!("feeder {id} is short of {n} parts");
            }
            let clean = a.without_feeder.is_empty() && a.short.is_empty();
            if cmd == "check" {
                return if clean {
                    println!("every part has a feeder with enough parts");
                    Ok(())
                } else {
                    cmd_nodes::fail("the feeders do not cover the board".into())
                };
            }
            if !clean && !partial {
                return cmd_nodes::fail("the feeders do not cover the board (use --partial to place only what can be placed)".into());
            }
            let out = args.get(2).ok_or("plan needs an output file")?;
            // the plan never goes over a file it was made from
            let same_file = |a: &str, b: &str| match (
                std::path::Path::new(a).canonicalize(),
                std::path::Path::new(b).canonicalize(),
            ) {
                (Ok(x), Ok(y)) => x == y,
                _ => a == b,
            };
            if args[..2]
                .iter()
                .chain(&seen_files)
                .any(|input| same_file(input, out))
            {
                return Err(format!(
                    "{out}: the output file is also an input; write the plan to a new file"
                ));
            }
            let mut p = plan(&parts, &feeders, &a, &s)?;
            // the planner gives the pick of a feeder; a loose part is picked where it was seen
            seen.take_loose(&mut p.placements, &specs, true)
                .map_err(|e| e.to_string())?;
            // written beside and renamed, so that a failure leaves the old plan whole
            let tmp = format!("{out}.tmp");
            fs::write(&tmp, p.to_json())
                .and_then(|()| fs::rename(&tmp, out))
                .map_err(|e| {
                    let _ = fs::remove_file(&tmp);
                    format!("{out}: {e}")
                })?;
            println!(
                "{} parts in {} batches, {:.0} mm of travel, about {:.0} s",
                p.placements.len(),
                p.batches,
                p.travel_mm,
                p.seconds
            );
            Ok(())
        }
        "schedule" => commands::schedule(args),
        "preflight" => commands::run_preflight(args),
        "simulate" => commands::simulate(args),
        "loadsheet" => commands::run_loadsheet(args),
        "setup-sheet" => commands::setup_sheet(args),
        "order-compare" => commands::order_compare(args),
        "config-check" => commands::config_check(args),
        "check-bottom" => commands::check_bottom(args),
        "tables-check" => commands::tables_check(args),
        "recipe-check" => commands::recipe_check(args),
        "import-centroid" => commands::import_centroid(args),
        "camera-calibrate" => cmd_tools::camera_calibrate(args),
        "camera-pattern" => cmd_tools::camera_pattern(args),
        "camera-combined" => cmd_tools::camera_combined(args),
        "parts-diff" => cmd_more::parts_diff(args),
        "config-diff" => cmd_more::config_diff(args),
        "fw-config-diff" => cmd_more::fw_config_diff(args),
        "toolpath-hash" => cmd_extra::toolpath_hash(args),
        "height-map" => cmd_extra::height_map(args),
        "equivalents" => cmd_extra::equivalents_cmd(args),
        "drag-plan" => cmd_extra::drag_plan(args),
        "machine-sheet" => cmd_more::machine_sheet(args),
        "board-stats" => cmd_more::board_stats(args),
        "queue-stock" => cmd_more::queue_stock(args),
        "feeder-deplete" => cmd_more::feeder_deplete(args),
        "feeder-refill" => cmd_more::feeder_refill(args),
        "feeder-return" => cmd_more::feeder_return(args),
        "variant-build" => cmd_more::variant_build(args),
        "package-gen" => cmd_tools::package_gen(args),
        "package-kicad" => cmd_tools::package_kicad(args),
        "place-learn" => cmd_tools::place_learn(args),
        "job-export" => commands::job_export(args),
        "aside-sheet" => commands::aside_sheet(args),
        "feeder-slots" => commands::feeder_slots(args),
        "simulate-runs" => commands::simulate_runs(args),
        "reel-runway" => commands::reel_runway(args),
        "nozzle-compare" => commands::nozzle_compare(args),
        "simulate-hotspots" => commands::simulate_hotspots(args),
        "queue-changeover" => cmd_more::queue_changeover(args),
        "job-diff" => cmd_more::job_diff(args),
        "camera-selftest" => cmd_flow::camera_selftest(args),
        "machine-template" => cmd_flow::machine_template(args),
        "lot-trace" => cmd_flow::lot_trace(args),
        "export-assembler" => cmd_flow::export_assembler(args),
        "split-job" => cmd_flow::split_job(args),
        "failure-odds" => cmd_flow::failure_odds(args),
        "pos-transform" => cmd_flow::pos_transform(args),
        "server-request" => cmd_server::server_request(args),
        "server-send" => cmd_server::server_send(args),
        "server-status" => cmd_server::server_status(args),
        "server-job" => cmd_server::server_job(args),
        "server-feeders" => cmd_server::server_feeders(args),
        "server-process" => cmd_server::server_process(args),
        "nozzle-zcal" => cmd_flow::nozzle_zcal(args),
        "panel-fids" => cmd_flow::panel_fids(args),
        "import-assembler" => cmd_flow::import_assembler(args),
        "bom-merge" => cmd_flow::bom_merge(args),
        "job-fingerprint" => cmd_shop::job_fingerprint(args),
        "serial-sign" => cmd_shop::serial_sign(args),
        "serial-verify" => cmd_shop::serial_verify(args),
        "shift-plan" => commands::shift_plan(args),
        "head-split" => cmd_shop::head_split(args),
        "footprint-check" => cmd_shop::footprint_check(args),
        "reject-report" => cmd_shop::reject_report(args),
        "retry-policy" => cmd_shop::retry_policy(args),
        "clearance" => cmd_shop::clearance_check(args),
        "bom-cost" => cmd_shop::bom_cost(args),
        "lot-age" => cmd_shop::lot_age(args),
        "export-fab" => cmd_fab::export_fab(args),
        "fab-check" => cmd_fab::fab_check(args),
        "convert-cpl" => cmd_fab::convert_cpl(args),
        "ipc-name" => cmd_fab::ipc_name(args),
        "footprint-find" => cmd_fab::footprint_find(args),
        "dfm-check" => cmd_fab::dfm_check(args),
        "stencil-apertures" => cmd_fab::stencil_apertures(args),
        "gerber-paste" => cmd_rows::gerber_paste(args),
        "reel-code" => cmd_rows::reel_code(args),
        "sim-busy" => cmd_fab::sim_busy(args),
        "sim-tower" => cmd_fab::sim_tower(args),
        "driver-check" => cmd_drive::driver_check(args),
        "driver-test" => cmd_drive::driver_test(args),
        "wiring-sheet" => cmd_drive::wiring_sheet(args),
        "driver-run" => cmd_drive::driver_run(args),
        "safety-replay" => cmd_drive::safety_replay(args),
        "homing-repeat" => cmd_drive::homing_repeat(args),
        "bringup" => cmd_drive::bringup(args),
        "import-openpnp" => cmd_import::import_openpnp(args),
        "assist" => cmd_import::assist_cmd(args),
        "align-iterate" => cmd_import::align_iterate(args),
        "vacuum-calibrate" => cmd_import::vacuum_calibrate(args),
        "test-board-gen" => cmd_import::test_board_gen(args),
        "server-discover" => cmd_server::server_discover(args),
        "tape-steps" => commands::tape_steps(args),
        "shift-oee" => commands::shift_oee(args),
        "server-calibrate" => cmd_server::server_calibrate(args),
        "job-import" => cmd_tools::job_import(args),
        "queue-add" => cmd_queue::queue_add(args),
        "queue-status" => cmd_queue::queue_status(args),
        "queue-confirm" => cmd_queue::queue_confirm(args),
        "queue-edit" => cmd_queue::queue_edit(args),
        "queue-run" => cmd_queue::queue_run(args),
        "nozzle-calibrate" => cmd_tools::nozzle_calibrate(args),
        "panelize" => cmd_tools::panelize(args),
        "polarity-sheet" => cmd_tools::polarity_sheet(args),
        "bom-order" => cmd_tools::bom_order(args),
        "bom-feeders" => cmd_tools::bom_feeders(args),
        "feeder-teach" => cmd_tools::feeder_teach(args),
        "stock" => cmd_tools::stock(args),
        "nozzle-life" => cmd_tools::nozzle_life(args),
        "bom-check" => cmd_tools::bom_check(args),
        "part-inspect" => cmd_vis::part_inspect(args),
        "fiducial-check" => cmd_vis::fiducial_check(args),
        "local-fids" => cmd_vis::local_fids(args),
        "vision-readings" => cmd_vis::vision_readings(args),
        "vision-marks" => cmd_vis::vision_marks(args),
        "feeder-check" => cmd_vis::feeder_check(args),
        "vision-test" => commands::vision_test(args),
        "camera-shots" => cmd_vis::camera_shots(args),
        "table-revision" => cmd_nodes::table_revision(args),
        "slot-bank" => cmd_nodes::slot_bank(args),
        "panel-compose" => cmd_nodes::panel_compose(args),
        "node-sim" => cmd_nodes::node_sim(args),
        "node-order" => cmd_nodes::node_order(args),
        "node-job" => cmd_nodes::node_job(args),
        "project" => cmd_project::project(args),
        other => Err(unknown_command(other)),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if eh3d_phoenix_pnp::gui::shot::wants_picture(&args) {
        #[cfg(feature = "gui")]
        return ExitCode::from(eh3d_phoenix_pnp::gui::window::take_picture(&args));
        #[cfg(not(feature = "gui"))]
        {
            eprintln!("error: this build has no window; build it with --features gui");
            return ExitCode::from(1);
        }
    }
    // the token of the server may live in the keychain of the system: only the program opens it, never a test that calls its code
    eh3d_serverclient::enable_system_keychain();
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(cmd_nodes::exit_code(&e))
        }
    }
}
