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
