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
