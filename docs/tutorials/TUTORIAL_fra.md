# Tutoriel : un premier travail dans le simulateur

Leçon 1 du [plan de formation](../TRAINING_PLAN.md). Vous allez faire un plan à partir des fichiers d'exemple et l'exécuter sur la machine simulée. Rien de tout cela ne déplace une machine réelle.

Il vous faut une chaîne d'outils Rust stable (1.95 ou plus récente) et une copie du dépôt. Lancez chaque commande depuis son dossier.

## 1. Compiler le programme

```bash
cargo build --release
```

## 2. Faire un plan

`examples/board.pos` est la liste des pièces avec leurs positions et leurs rotations ; `examples/feeders.csv` dit où chaque sorte de pièce est prélevée.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` contient maintenant les trajets de la tête : quelle pièce est prise dans quel alimentateur, dans quel ordre et avec quelle buse. Ouvrez-le et regardez les premiers placements.

## 3. Exécuter cinq étapes dans le simulateur

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

Le programme exécute les cinq premières étapes du travail sur une machine simulée et enregistre où il s'est arrêté dans `examples/job_state.json`. Relancez la commande avec un `--steps` plus grand : le travail reprend après les pièces déjà posées.

## 4. Voir quel alimentateur va dans quel emplacement

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Ouvrir la fenêtre

```bash
cargo run --release --features gui
```

Utilisez le bouton **Examples** pour charger la carte d'exemple, la vue **Produce** pour démarrer, mettre en pause et faire avancer le travail pas à pas, et l'arrêt général, au début de la barre d'outils, pour tout arrêter.

## Ce que vous avez appris

* Les pièces, les alimentateurs et la machine sont trois fichiers distincts.
* Un plan est un fichier que l'on peut lire avant que rien ne s'exécute.
* Un travail arrêté reprend là où il s'est arrêté.

Suite : la leçon 2 du plan de formation, le fichier de la machine.

## Leçon 2. Le fichier de la machine

La machine est un fichier de réglages. Copiez-le, ouvrez la copie, mettez `read_max_ms` à `5` et exécutez :

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

Le programme refuse la valeur et nomme la ligne et la plage : une valeur fausse n'est jamais rabotée pour passer. Remettez la valeur et relancez. Supprimez la copie à la fin.

## Leçon 3. Boîtiers et composants

Ouvrez `examples/packages.csv` et `examples/catalog.csv` : hauteurs, buses et taille d'un corps. Un composant hérite de son boîtier ce qu'il ne dit pas.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

Un composant haut oblige la tête à voyager plus haut : une hauteur fausse est un choc sur une vraie machine. `check` nomme les composants sans alimentateur et les alimentateurs qui se vident.

## Leçon 4. La fiche de préparation

Établissez la fiche de préparation de la carte d'exemple pour dix cartes et lisez-la de haut en bas :

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

Elle dit quel alimentateur va dans quel emplacement, ce qui manque, quelles buses il faut, quels étalonnages sont réglés, et finit par les contrôles mécaniques à faire avant d'accuser un étalonnage. La commande finit avec 2 quand il manque des composants ou des réglages.

## Leçon 5. Arrêter

Exécutez trois pas, gardez l'état puis ouvrez la fenêtre :

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Relancez la première commande avec un `--steps` plus grand : le travail continue et finit comme s'il ne s'était jamais arrêté. Dans la fenêtre, chargez l'exemple, mettez en pause, avancez pas à pas, puis appuyez sur l'arrêt général (le bouton au début de la barre d'outils, ou Échap). Acquittez-le avant que quoi que ce soit bouge de nouveau.

## Leçon 6. Le pilote

Le pilote écrit les lignes que recevrait un contrôleur ; ici le contrôleur est simulé :

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` dit ce que contient un profil. Dans la troisième commande le contrôleur se met en défaut à la cinquième ligne : le pilote ne devine pas, il s'arrête, le dit et la commande finit avec 2. Rien de tout cela n'atteint une vraie machine.
