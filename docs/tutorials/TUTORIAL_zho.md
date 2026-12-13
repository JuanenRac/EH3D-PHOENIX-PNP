# 教程：在模拟器中运行第一个作业

这是[培训计划](../TRAINING_PLAN.md)的第 1 课。你将用示例文件制定一个计划，并在模拟的机器上运行。这里的任何操作都不会驱动真实的机器。

你需要稳定版的 Rust 工具链（1.95 或更高）和仓库的副本。请在仓库文件夹中运行每条命令。

## 1. 构建程序

```bash
cargo build --release
```

## 2. 制定计划

`examples/board.pos` 是带有位置和旋转角度的零件清单；`examples/feeders.csv` 说明每种零件从哪里取。

```bash
cargo run --release -- plan examples/board.pos examples/feeders.csv examples/plan.json --nozzles 2
```

`examples/plan.json` 现在记录了机头的行程：哪个零件从哪个供料器取、按什么顺序、用哪个吸嘴。打开它，看看最初的几次贴装。

## 3. 在模拟器中运行五步

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state.json --steps 5
```

程序在模拟的机器上运行作业的前五步，并把停止的位置保存到 `examples/job_state.json`。用更大的 `--steps` 再运行一次同样的命令：作业会从已贴装的零件之后继续。

## 4. 查看哪个供料器放进哪个槽位

```bash
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet.csv --packages examples/packages.csv
```

## 5. 打开窗口

```bash
cargo run --release --features gui
```

用 **Examples** 按钮载入示例电路板，在 **Produce** 视图中开始、暂停和单步运行作业，并用工具栏最前面的全局停止来停下一切。

## 你学到了什么

* 零件、供料器和机器是三个独立的文件。
* 计划是一个可以在任何东西运行之前阅读的文件。
* 被停止的作业会从停止的地方继续。

下一步：培训计划的第 2 课，机器文件。
