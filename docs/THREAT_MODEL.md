# Threat model - EH3D-PHOENIX-PNP

This note says what the program protects, what it does not trust, where input enters, what stops a mistake and what is left open. It is written from the code of the repository. Everything the program does with a machine is a simulation (`simulator` or `host-test` evidence); nothing was tried on a real machine, node, camera or feeder.

## What is protected

* The people and the machine: the program must never make a machine do more than its controller and its safety rules allow. The limits, the interlocks and the emergency stop belong to the machine and the controller; the rules here can only make a profile safer.
* The jobs and the boards: a plan or a queue that is changed, run twice or run on the wrong revision of a board wastes parts or damages boards.
* The secrets of the person: the token of the server and the key of the station are never printed and, by default, are kept in the keychain of the system and not in the settings file.
* The files of the person: input files are never written over, and the files of OpenPnP are only read.

## What is not trusted

* Every input file: position files (KiCad, Altium, EAGLE, assembly houses), tables of parts, feeders, packages and bills of materials, driver profiles, recipes, process files, hook rules, images of reel codes and files of OpenPnP. They are parsed with limits and with errors that say the line, never executed and never trusted to be well formed.
* Everything that comes from a node, a controller or the server: a silent link, an answer that does not confirm a safe stop, an unauthorized order or an interlock are handled as faults; the unconfirmed lines of a safe stop are told to the operator by name.
* The hook programs and the batch files the operator points at (see below).

## Entry points

1. **Files read by the commands and the window.** Size and count limits and numbered errors; the crate forbids unsafe code (`#![forbid(unsafe_code)]`).
2. **Hooks** (`src/hooks.rs`): the only place that starts another program. They are off until the setting `hooks` is on; the program is the name of a file in the folder of the rules file (letters, digits, `.`, `_`, `-`; no path, no search of the system, no shell, no link out of the folder); arguments are passed one by one and never through a shell, with at most 8 of 256 characters without control characters; at most 50 rules, a limit of runs per job, a timeout per run and an output cut to 4096 bytes; a batch file is allowed with a warning because what is inside it is not looked at. A failing hook changes nothing about the job. `--hooks-dry-run` lists what would run and runs nothing.
3. **The link to the EH3D server** (`server-send`, `server-status`, `server-job`, `server-feeders`, `server-process`, `server-calibrate`). They work only with `mode = server`, never move anything here (the machine is the server's) and send the token without printing it. A job is started from the program only with `server-job ID --authorize`, which takes the hash of the plan.
4. **The queue of jobs** (`queue-add`, `queue-confirm`, `queue-run`): when the queue asks for confirmation, a job whose plan was not confirmed does not run; the queue is written after every board so that stopping loses at most the board that was under way.
5. **The nodes** (feeder and head), reached through the server, the node simulator or, with `node-order` and `node-job`, directly over plain HTTP on the local network. A question and a stop are always sent; what moves needs the setting `node_orders` (off by default) and `--confirm`. The tokens of the nodes are never printed and never copied into a project file. The authentication of the nodes lives in their firmware; HTTP is not encrypted, so anyone who can read the local network can read the token. No firmware has been driven this way.
6. **The general stop key.** It is off by default (`global_stop_key`). When it is on it reads the keyboard hook of Windows through a dependency to hear Esc while another program has the focus; only the press of Esc is looked at, nothing is kept or sent, and the window says that it is on. Other systems say that it cannot be read.
7. **Reading of reel codes** from a picture: behind the feature `reel-code` (the `rxing` crate), off by default; without it only the text of a code is taken.
8. **The window.** The queue panel starts the command-line program that sits next to the window (`phoenix-pnp`), with arguments passed one by one and no shell; the window does not choose any other program.

## Controls that stand

* Everything that could move a machine is off by default or needs an explicit confirmation; every safety option is a switch with the safe value as the default.
* Jobs are planned before they run, with what is missing said first; faults can be forced in the simulator to test the answers.
* The token is read from the keychain by default (`server_token_keychain`); a token still in the settings file is moved there.
* Tests for the rules above (the hooks, the queue, the keychain and the safe-stop answers).

## What is left open

* **The scope of the review.** The command line, the readers and the window of this program have not had an independent safety review. The nodes and the server were reviewed separately, and their open items (transport without encryption between server and nodes, a token check that accepts any answer that is not a refusal) belong to those repositories.
* **The key hook** is a dependency that calls into the system; the crate itself stays free of unsafe code, but the dependency does not.
* **A batch file as a hook** runs with the rights of the operator; the rules file is the list of what may run, and who can write to that folder can choose what runs.
* **Evidence.** No capability is proven on a machine; what is marked `simulator` or `host-test` has not been seen in the field.

## Not a boundary

The program is an operator tool. It does not protect against someone who already has the account of the operator, the settings file or the folder of the hooks. The protection is against a wrong file, a wrong number, a wrong click and a silent or misbehaving node.
