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

## 第 2 课：机器文件

机器就是一个设置文件。复制一份，打开副本，把 `read_max_ms` 改为 `5`，然后运行：

```bash
cp examples/machine.cfg examples/my_machine.cfg
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/my_machine.cfg --steps 1
```

程序拒绝该值并指出行号和范围：错误的值绝不会被截成合法值。改回原值后再运行一次，结束后删除副本。

## 第 3 课：封装与元件

打开 `examples/packages.csv` 和 `examples/catalog.csv`：高度、吸嘴和本体尺寸。元件未写明的内容从其封装继承。

```bash
cargo run --release -- check examples/board.pos examples/feeders.csv
cargo run --release -- loadsheet examples/board.pos examples/slots.csv examples/loadsheet3.csv --packages examples/packages.csv
```

较高的元件要求贴装头在更高处移动，因此高度写错在真实机器上就是碰撞。`check` 会列出没有供料器的元件和即将用尽的供料器。

## 第 4 课：备料单

为示例电路板生成十块板的备料单，并从头到尾阅读：

```bash
cargo run --release -- setup-sheet examples/board.pos examples/feeders.csv --packages examples/packages.csv --config examples/machine.cfg --boards 10
```

它说明哪个供料器放在哪个槽位、缺什么、需要哪些吸嘴、哪些校准已设置，最后列出在怀疑校准之前应做的机械检查。缺少元件或设置时命令以 2 结束。

## 第 5 课：停止

运行三步并保存状态，然后打开窗口：

```bash
cargo run --release -- simulate examples/board.pos examples/feeders.csv --config examples/machine.cfg --state examples/job_state5.json --steps 3
cargo run --release --features gui
```

用更大的 `--steps` 再运行第一条命令：作业继续，结果与从未停止时相同。在窗口中载入示例，暂停并单步执行作业，再按全局停止（工具栏开头的按钮或 Esc）。确认之后任何部件才能再次移动。

## 第 6 课：驱动

驱动写出控制器将收到的指令行；这里的控制器是模拟的：

```bash
cargo run --release -- driver-check examples/driver_marlin.cfg
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_marlin.cfg --packages examples/packages.csv --fault halt@5
cargo run --release -- driver-run examples/board.pos examples/feeders.csv examples/driver_klipper.cfg --packages examples/packages.csv
```

`driver-check` 说明配置文件的内容。第三条命令中控制器在第五行故障停机：驱动不做猜测，停下并如实报告，命令以 2 结束。这些内容不会到达任何真实机器。
