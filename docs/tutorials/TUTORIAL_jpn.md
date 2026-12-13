# チュートリアル：シミュレーターで最初のジョブ

[トレーニング計画](../TRAINING_PLAN.md)のレッスン1です。サンプルファイルから計画を作り、シミュレートされたマシンで実行します。ここでの操作は実際のマシンを動かしません。

安定版の Rust ツールチェーン（1.95 以降）とリポジトリのコピーが必要です。各コマンドはリポジトリのフォルダーで実行してください。

## 1. プログラムをビルドする

```bash
cargo build --release
```

## 2. 計画を作る

`examples/board.pos` は部品の位置と回転の一覧、`examples/feeders.csv` は各種類の部品をどこから取るかを示します。

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` にヘッドの移動が入ります。どの部品をどのフィーダーから、どの順番で、どのノズルで取るかです。開いて最初の実装を見てください。

## 3. シミュレーターで5ステップ実行する

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

プログラムはジョブの最初の5ステップをシミュレートされたマシンで実行し、止まった位置を `examples/job_state.json` に保存します。`--steps` を大きくして同じコマンドをもう一度実行すると、ジョブは実装済みの部品の続きから進みます。

## 4. どのフィーダーをどのスロットに入れるか確認する

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. ウィンドウを開く

```bash
cargo run --release --features gui
```

**Examples** ボタンでサンプル基板を読み込み、**Produce** ビューでジョブの開始・一時停止・ステップ実行を行い、ツールバーの先頭にある全体停止ですべてを止めます。

## 学んだこと

* 部品、フィーダー、マシンは3つの別々のファイルです。
* 計画は、何かが動く前に読めるファイルです。
* 止めたジョブは、止まった場所から続きます。

次は：トレーニング計画のレッスン2、マシンファイルです。
