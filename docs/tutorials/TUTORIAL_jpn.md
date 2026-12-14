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

## レッスン 2. 機械ファイル

機械は設定ファイルです。コピーを作って開き、`read_max_ms` を `5` に変えて実行します。

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

プログラムは値を拒否し、行と範囲を示します。誤った値が丸められて通ることはありません。値を戻して再実行し、終わったらコピーを削除します。

## レッスン 3. パッケージと部品

`examples/packages.csv` と `examples/catalog.csv` を開きます。高さ、ノズル、本体の寸法があります。部品は自分で指定しない値をパッケージから引き継ぎます。

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

背の高い部品ではヘッドをより高く移動させる必要があるため、高さの誤りは実機では衝突になります。`check` はフィーダーのない部品と足りなくなるフィーダーを示します。

## レッスン 4. 段取り表

サンプル基板 10 枚分の段取り表を作り、上から順に読みます。

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

どのフィーダーをどのスロットに入れるか、何が足りないか、必要なノズル、設定済みの校正を示し、校正を疑う前に行う機械的な点検で終わります。部品や設定が足りない場合、終了コードは 2 です。

## レッスン 5. 停止

3 ステップ実行して状態を保存し、ウィンドウを開きます。

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

最初のコマンドを大きい `--steps` で再実行すると、ジョブは続き、一度も止まらなかった場合と同じ結果で終わります。ウィンドウではサンプルを読み込み、一時停止とステップ実行をしてから全停止（ツールバー先頭のボタンか Esc）を押します。何かを再び動かす前に確認操作をします。

## レッスン 6. ドライバー

ドライバーはコントローラーが受け取る行を書き出します。ここではコントローラーは模擬です。

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` はプロファイルの内容を示します。3 番目のコマンドではコントローラーが 5 行目で異常停止します。ドライバーは推測せず、停止してそれを伝え、コマンドは終了コード 2 で終わります。実機には何も届きません。
