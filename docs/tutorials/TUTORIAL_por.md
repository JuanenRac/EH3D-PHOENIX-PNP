# Tutorial: um primeiro trabalho no simulador

Lição 1 do [plano de formação](../TRAINING_PLAN.md). Vai fazer um plano com os ficheiros de exemplo e executá-lo na máquina simulada. Nada disto move uma máquina real.

Precisa de uma cadeia de ferramentas Rust estável (1.95 ou mais recente) e de uma cópia do repositório. Execute cada comando a partir da sua pasta.

## 1. Compile o programa

```bash
cargo build --release
```

## 2. Faça um plano

`examples/board.pos` é a lista de peças com as suas posições e rotações; `examples/feeders.csv` diz de onde se recolhe cada tipo de peça.

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` contém agora as viagens da cabeça: que peça se recolhe de que alimentador, em que ordem e com que bico. Abra-o e veja as primeiras colocações.

## 3. Execute cinco passos no simulador

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

O programa executa os cinco primeiros passos do trabalho numa máquina simulada e guarda onde parou em `examples/job_state.json`. Repita o comando com um `--steps` maior: o trabalho continua a partir das peças já colocadas.

## 4. Veja que alimentador vai em que ranhura

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. Abra a janela

```bash
cargo run --release --features gui
```

Use o botão **Examples** para carregar a placa de exemplo, a vista **Produce** para iniciar, pausar e avançar o trabalho passo a passo, e a paragem geral, no início da barra de ferramentas, para parar tudo.

## O que aprendeu

* As peças, os alimentadores e a máquina são três ficheiros distintos.
* Um plano é um ficheiro que se pode ler antes de qualquer coisa funcionar.
* Um trabalho parado continua onde parou.

Seguinte: a lição 2 do plano de formação, o ficheiro da máquina.

## Lição 2. O ficheiro da máquina

A máquina é um ficheiro de definições. Copie-o, abra a cópia, mude `read_max_ms` para `5` e execute:

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

O programa recusa o valor e indica a linha e o intervalo: um valor errado nunca é cortado para caber. Reponha o valor e volte a executar. Apague a cópia no fim.

## Lição 3. Encapsulamentos e peças

Abra `examples/packages.csv` e `examples/catalog.csv`: alturas, bicos e o tamanho de um corpo. Uma peça herda do seu encapsulamento o que não indica.

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

Uma peça alta obriga a cabeça a deslocar-se mais acima, por isso uma altura errada é um choque numa máquina real. O `check` indica as peças sem alimentador e os alimentadores que se esgotam.

## Lição 4. A folha de preparação

Crie a folha de preparação da placa de exemplo para dez placas e leia-a de cima a baixo:

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

Diz que alimentador vai em que posição, o que falta, que bicos são precisos, que calibrações estão definidas e termina com as verificações mecânicas a fazer antes de culpar uma calibração. O comando termina com 2 quando faltam peças ou definições.

## Lição 5. Parar

Execute três passos, guarde o estado e abra a janela:

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

Repita o primeiro comando com um `--steps` maior: o trabalho continua e termina como um que nunca parou. Na janela carregue o exemplo, faça pausa, avance passo a passo e prima a paragem geral (o botão no início da barra de ferramentas, ou Esc). Confirme-a antes de algo voltar a mover-se.

## Lição 6. O controlador

O controlador de movimento escreve as linhas que a placa receberia; aqui a placa é simulada:

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

O `driver-check` diz o que um perfil contém. No terceiro comando a placa entra em paragem na quinta linha: o programa não adivinha, para, informa e o comando termina com 2. Nada disto chega a uma máquina real.
