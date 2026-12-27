<div align="center">

<img src="assets/banner.svg" alt="claude-nes" width="100%">

**一个由 AI 从零写出的周期级精确红白机（NES / Famicom）模拟器，Rust 编写，一夜完成。**<br>
A cycle-accurate NES emulator written from scratch by AI in one night · **[English](../README.md)**

[![tests](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml/badge.svg)](https://github.com/congyuemao/claude-nes/actions/workflows/ci.yml)
[![release](https://img.shields.io/github/v/release/congyuemao/claude-nes?color=f4a340)](https://github.com/congyuemao/claude-nes/releases)
[![license: MIT](https://img.shields.io/badge/license-MIT-3fbf3f)](../LICENSE)
![made with Rust](https://img.shields.io/badge/made%20with-Rust-b7410e?logo=rust)
![WebAssembly](https://img.shields.io/badge/WebAssembly-player-654ff0?logo=webassembly&logoColor=white)
![platforms](https://img.shields.io/badge/runs%20on-Windows%20·%20macOS%20·%20Linux%20·%20browser-16205a)

### [▶ 在线试玩](https://congyuemao.github.io/claude-nes/) &nbsp;·&nbsp; [⬇ 下载](https://github.com/congyuemao/claude-nes/releases/latest) &nbsp;·&nbsp; [📊 成绩单](#-成绩单) &nbsp;·&nbsp; [🌙 一夜的故事](#-一夜的故事)

<img src="assets/hero.gif" width="512" alt="内置原创游戏《接星星》在 claude-nes 里运行：标题画面，然后是自动演示">

<sub>《接星星》（Star Basket）：Claude 为这个模拟器另写的原创游戏。你自己的 `.nes`、`.fds`、`.zip` 文件只在浏览器里运行，不会上传。</sub>

</div>

<br>

<table align="center">
<tr>
<td align="center"><h2>8991 / 8991</h2>nestest CPU 日志逐行一致<br>连周期数都一致</td>
<td align="center"><h2>147 / 147</h2>AccuracyCoin<br>硬件实测精度考卷</td>
<td align="center"><h2>231 / 231</h2>计分的 ROM 测试<br>（blargg 等）</td>
<td align="center"><h2>1931 / 1933</h2>正版卡带能进入<br>正常画面</td>
</tr>
</table>

## ✨ 亮点

- ⏱️ **周期级精确。** CPU 按总线周期、PPU 按像素点运行，共用一个主时钟，DMA 像真机一样“偷”周期：计分的 ROM 测试 231/231，AccuracyCoin 147/147。
- 🧩 **124 种卡带芯片，外加 FDS 磁碟机和 Vs. 街机。** BootGod 卡带数据库里的芯片全部实现，从 NROM 到 MMC5；游戏要换盘面时会自动换。
- 🔊 **声音按真机校准。** 36 段测试音对照 NES-001 录音的平均相对电平误差为 4.4%，采用[带限降采样](audio-resampling.md)，还支持 FDS、VRC6、VRC7（FM 合成）、Sunsoft 5B、Namco 163、MMC5 扩展音源。
- 📺 **想要显像管味就有。** 模拟 NTSC 复合视频信号的解码；真机画面每秒 30 次的彩色纹路闪烁被混合掉，液晶屏上也是稳的。
- 🌐 **到处能跑。** 单文件网页版（WebAssembly，免安装），以及 Windows、macOS、Linux 桌面版。
- 💾 **存档带着走，也丢不了。** 在网页上玩到一半，导出存档，到桌面版接着玩，再带回来也行。同一个游戏开了两份、磁盘满了、存到一半崩溃，原来的存档都还在。
- 🎮 **细节齐全。** 即时存档、电池存档、光枪、打砖块旋钮、Family BASIC 键盘、双手柄、手机触屏按键、快进。
- 🔁 **每个数字都能复现，也说清楚分量。** 每次提交 GitHub Actions 都会用固定版本的考卷全部重跑，并写明哪些是考卷自己判的、哪些是我们测量或比对的。

<p align="center">
<img src="assets/crt.png" width="760" alt="《接星星》标题：左边是原始像素，右边是 NTSC 复合视频滤镜"><br>
<sub>左：原始像素；右：NTSC 复合视频滤镜（桌面版按 <kbd>F9</kbd>）。</sub>
</p>

## 🌙 一夜的故事

这是一个实验：AI 能不能写出“很难写对、但很容易检验”的软件？红白机模拟器两样都占：
有几百个测试 ROM 给它打分，随便拿个游戏一跑，好不好一眼就能看出来。

| | |
|---|---|
| **2026-12-08 16:48 UTC** | GitHub 记录的建仓时间。 |
| **10 小时 53 分后** | **[v0.1.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.1.0)** 发布前的最后一次改动，作为“一夜版”固定下来，不再改动（[试玩](https://congyuemao.github.io/claude-nes/v0.1.0/)）。 |
| **再过约 8 小时** | **[v0.2.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.2.0)**：加上 FDS 磁碟机和正版游戏库成绩（[试玩](https://congyuemao.github.io/claude-nes/v0.2.0/)）。 |
| **再过约 15 小时** | **[v0.3.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.3.0)**：整理代码、方便以后维护，成绩不变，快了约 3%（[试玩](https://congyuemao.github.io/claude-nes/v0.3.0/)）。 |
| **再过约 14 天** | **[v0.4.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.4.0)**：速度约为原来的三倍、成绩不变，存档可以在网页版和桌面版之间搬，去掉尖细杂音（[试玩](https://congyuemao.github.io/claude-nes/v0.4.0/)）。 |
| **再过约 3 天** | **[v0.5.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.5.0)**：Codex 和别的 AI 独立审查了四轮，逐条核实、修复。存档不会再被悄悄覆盖，考卷判分更严，几十个游戏第一次能启动、画面正常或存得下进度（[试玩](https://congyuemao.github.io/claude-nes/v0.5.0/)）。 |
| **之后** | 在 `main` 上继续打磨。每个发布版都保留自己的试玩地址。 |

架构设计和 CPU、PPU、总线时序、测试框架、按真机录音校准声音由 **Claude**（Anthropic）完成；APU、大部分卡带芯片、
桌面版和网页版、即时存档、光枪和打砖块旋钮手柄、NTSC 电视滤镜由 **Codex**（OpenAI）作为后台助手编写，
Codex 还做了一轮独立代码审查，问题均已修复。每一处改动都要先过下面的测试 ROM。完整过程见提交历史。

## 📊 成绩单

所有数字都可以复现：任何人克隆仓库后运行 `scripts/fetch-test-roms.sh` 和下面的命令即可得到同样结果；
GitHub Actions 在每次提交时自动重跑，完整表格公开在每次运行的摘要里。**没通过的项目照实列出，不隐藏。**

| 考核 | 结果 | 说明 |
|---|---|---|
| nestest（CPU 全部官方 + 非官方指令） | **8991 / 8991 行完全一致**，连每条指令的周期数都一致 | 与标准日志逐行对比 |
| 测试 ROM 合集（blargg 等业内通用考卷） | **231 / 231 道计分考卷全部通过** | 228 个不同的 ROM，有的用几种操作各跑一次；另有 1 个只观察、不计分 |
| [TASVideos NES 精度考卷清单](https://tasvideos.org/EmulatorResources/NESAccuracyTests)（156 个 ROM） | **156 个里通过 155 个，1 个不计分（本地）** | 不是官方成绩。134 个由考卷自己判定，2 个打印数值、对照它的说明；9 个只发声音，由我们测量；10 个只有画面，和人工看过的画面比对。v0.4.0 写的是 156 / 156，但其中 4 个混音考卷“跑完就算过”，什么也没证明（现在真正测量声音）；[`scanline`](../tests/FRAMES.md) 每四帧有一帧会露出几个错误标记的小点，那份清单里两台真机也不通过，所以改为只观察 |
| AccuracyCoin（147 项硬件实测精度考卷，2025 年新出） | **147 / 147 满分** | 版本 `a4807f1`（2026-12-03），ROM SHA-1 `e7d784e0...` |
| Holy Mapperel（卡带芯片考卷：换页、存档 RAM、CHR、IRQ） | **40 / 40 全部通过** | v0.02 发布版的全部配置 |
| 声音和真机对比（volume_tests，36 个音） | 与 NES-001 真机录音相比，**各声道音量平均误差 4.4%** | 最大 11.5%（短周期噪声 17.8%），[逐音数据](sound-levels.md)。考卷自带的约 2010 年版本模拟器录音：FCEUX 9.5%，Nintendulator 17% |
| 卡带芯片覆盖 | **124 种，外加 FDS 磁碟机和 Vs. UniSystem 街机** | BootGod 卡带数据库（2017 快照）中 2028 条正版、121 条非授权卡带记录用到的所有芯片均已实现（100%），另有 V.R. Technology OneBus（NES 2.0 第 256 号）、Bandai 卡拉 OK 录音棚（188 号）和近年复刻卡带用的 AA6023（268 号）；注意“有芯片支持”不等于“每个游戏都验证过”，见局限说明 |
| **红白机正版游戏库**（项目发起人自己下载的 1251 个游戏的公开合集：1933 个卡带文件、264 个磁碟机磁盘；不在本仓库里） | **卡带 1931 / 1933、磁盘 263 / 264 能进入看起来正常的画面** | 卡带每个跑 30 秒、磁盘每个跑 2 分钟，按脚本按 Start/A，逐张人眼查看最后的截图（三个助手分担，被标出的全部再复查）。磁盘自动换面。只检查能否启动和前几个画面，不是通关。v0.5.0 把每个卡带的前 10 秒、每张磁盘的前 20 秒和 v0.4.0 逐帧比对，有变化的重新看过。没过的列在局限说明里 |
| **392 个汉化版商业游戏**（项目发起人自己下载的公开合集，不在本仓库里） | **391 / 392 能进入看起来正常的画面** | 每个游戏跑 30 秒，按脚本按 Start/A，然后逐张人眼查看截图。这只检查能否启动、前几个画面是否正常，不是完整通关。没过的 1 个列在局限说明里 |
| 日版扩展音源 | FDS 磁碟机（波形表加调制）、VRC6、VRC7（FM 合成）、Sunsoft 5B、Namco 163、MMC5 | |
| 速度 | 多数游戏在本机是实时速度的 10–15 倍（开声音 640–900 帧/秒，MMC5 游戏约 380），浏览器（WebAssembly）430–560 帧/秒，全精度模式 | 实时速度为 60 帧/秒 |

<details>
<summary><b>考卷分类，以及不计分的考卷</b></summary>

| 类别 | 结果 |
|---|---|
| CPU 指令、指令时序、中断、伪读写、复位 | 全部通过 |
| PPU 垂直消隐 / NMI 时序、显存、开路总线、读缓冲、OAM | 全部通过 |
| 精灵 0 碰撞（11 个）、精灵溢出（5 个，含时序） | 全部通过 |
| APU（apu_test、blargg 2005 合集、APU 复位、PAL 制式 APU） | 全部通过 |
| APU 混音（方波、三角波、DMC）：测试音和它的反相波形必须互相抵消，程序实测残余音量 | 全部通过（残余为提示音的 2–3%，标准是 10% 以内） |
| APU 混音（噪声）：必须渐强渐弱、不能带出音调，音量和每一位波形都要对 | 通过，按[我们自己的测量方法](noise-test.md)，依据是考卷的程序和公开的混音公式 |
| DMC 缓冲保留、延迟、状态轮询与中断 | 全部通过，按[我们自定的波形标准](dmc-tests.md)判分，依据是 blargg 公开的真机实验 |
| 各声道音量和真机录音对比（volume_tests） | 通过（平均误差 4.4%，标准是 6% 以内；除短周期噪声外，每个音不超过 20%） |
| DMA（精灵 DMA 与 DMC DMA 冲突、读寄存器时的 DMA） | 全部通过 |
| 手柄：read_joy3（程序模拟按键）、打砖块旋钮 PaddleTest3（程序模拟转动旋钮） | 全部通过 |
| MMC3 / MMC3A / MMC6 中断 | 全部通过 |
| 画面类演示（nmi_sync、滚屏、调色板、dpcmletterbox、mmc5exram、nestest 菜单、开 NTSC 滤镜的 tvpassfail） | 全部通过：对照每个 ROM 的说明用眼睛核对[其中几帧](../tests/FRAMES.md)，再用画面校验码锁定。这只能防止以后变样，不是真机证据 |
| Holy Mapperel 卡带考卷（40 种配置） | 全部通过 |

**一个“通过”值多少。** 两份清单合起来用到 235 个不同的 ROM：

| 数量 | 由谁判定 |
|---|---|
| 212 | ROM 自己：blargg 的 `$6000` 协议，或屏幕上的结论 |
| 2 | ROM 打印一个数值，它的说明写了哪些是对的（`accept=`） |
| 9 | 我们测量声音（DMC、混音、音量）：ROM 自己听不见 |
| 11 | 画面和人工看过、记录下来的一致（[是哪些、检查不出什么](../tests/FRAMES.md)） |
| 1 | 没有：`scanline.nes` 只观察，不计分 |

判分程序很严格：标签写错、文件不存在、成绩单写不出来、清单里没有计分项、主机死机、跑完却没说“通过”，都不算过。
每个考卷文件都是[来源明确的固定版本](../tests/SOURCES.md)，自动测试跑之前先核对[记录好的 SHA-256](../tests/inputs.sha256)。

三个 MMC3 系列考卷（`6-MMC3_alt`、`5.MMC3_rev_A`、`6-MMC6`）考的是老版芯片，而它们的 iNES 文件头无法标明芯片版本。
和其他模拟器的游戏数据库一样，[crates/nes-cart/src/db.rs](../crates/nes-cart/src/db.rs) 按 CRC32 识别这三个文件并设定芯片版本；
NES 2.0 文件头可以直接标明（子类型 4 / 1）。

</details>

<details>
<summary><b>老式 iNES 1.0 文件头怎么处理</b>（游戏合集需要的兼容，不影响任何精度成绩）</summary>

汉化版和改版游戏当年是在比原装芯片更“宽松”的模拟器上测试的，而且用的都是老式 iNES 1.0 文件头。
**只对 iNES 1.0 文件头**，模拟器提供这些游戏实际需要的行为（是逐个跟踪它们的运行找出来的）：
MMC3 在程序超过 512 KB 时使用全部 8 位换页（FCEUX、Mesen 也这样）；大小不是 2 的幂的文件（如 640 KB = 512 + 128 KB）
按“一大一小两块芯片、小芯片在上半区重复出现”来解析；忽略 MMC3 `$A001` 的存档 RAM 开关（FCEUX 也这样）；
`$5000-$5FFF` 提供 4 KB 内存；1 MB 的游戏写 `$5000` 的第 2 位选择高 512 KB（1 MB 汉化 RPG 引擎用这个换页）；
GxROM 和 BNROM 不做总线冲突。NES 2.0 文件头仍然严格按真机行为。MMC1 的 SUROM 外层换页只用于 512 KB 的游戏：
256 到 512 KB 之间的大小只有扩容改版才有，它们需要把文件里真正的最后一页固定在 `$C000`。
上面所有精度成绩都没有变化。在这 392 个游戏上，最初那个“10 秒开机检查”从 372 个提高到 386 个。

正版游戏库又暴露出一批 iNES 1.0 文件头描述不了的卡带。同样只对 iNES 1.0 生效，精度成绩不变，392 个汉化游戏的截图也一张没变：
Bandai 16 号根据游戏发出的第一个字节分辨 X24C01 和 24C02 存档芯片，芯片数据线按开漏（线与）处理，CHR RAM 的卡带识别为 153 号或 157 号（Datach）；
没写子型号的 VRC2/VRC4 存档 RAM 始终可用，接线方式由第一次写图块寄存器的地址判定；写 `$C000-$FFFF` 的 33 号卡带是 TC0690（48 号）；
没有电池的 MMC1 不理会 MMC1B 的“关闭 RAM”位（早期的 MMC1A 没有这一位）。另外还有：8 KB 程序的 NROM、写成 3 号的防拷 CNROM（185 号）、
带“四屏”位的 88 号按 154 号处理、Irem G-101 的工作 RAM、写 `$6000` 的 66 号按 Jaleco 140 号处理、《Nantettatte!! Baseball》子卡带（144 KB 的 68 号）、
153 号存档 RAM 开机为 `$FF`；写成 70、80 号但开头就写了镜像位的，其实是 152、207 号；文件头写的图块比文件里实际的多时，存储页重复出现。
文件头没写制式时，文件名带 PAL 国家标记（“(E)”“(Europe)”“(F)”“(A)”等）的按 PAL 运行，合集里有 238 个这样的文件。

从游戏本身看不出来的，靠[已知卡带数据库](../crates/nes-cart/src/db.rs)按 CRC32 识别，其他模拟器也是这样做的。里面有：老文件头漏写的电池
（v0.5.0 之前，合集里有 50 多个正版游戏从来存不下进度，包括《勇者斗恶龙 4》《伊苏 3》）、带 16 或 32 KB 内存的 MMC1 卡带、第一代 MMC1 芯片、写错的镜像位、
日版自己的打砖块旋钮、Vs. 街机、两个为 PAL 主机做的中文游戏，以及一个开机内存全为零就会卡死的游戏。资料来源是 NesCartDB、NES 2.0 文件头数据库和 MAME；NES 2.0 文件头永远不会被覆盖。

</details>

### 已知局限（照实说明）

- 本仓库不包含任何商业游戏。正版游戏库只检查了能否启动，没有通关。有两个卡带文件进不了正常画面，都是坏档：《Mario Bros. (W) [HL]》没有文件头，《Galaxian (J) (Evercade) [b1]》的文件头是错的。
  磁盘也有一张不行：《Baltron》是卡带版的盗版移植，开始游戏约一秒后卡死，因为它的防拷贝代码要检查内存里的几个数值，而磁盘和 BIOS 都不会写入这些数值。卡带版正常。
- 392 个汉化版里，超级贪吃蛇会卡死：它读手柄时误写了 `$4017`，打开了 APU 帧中断却从不清除，放到真机上也会卡。
  吞食天地2 每帧要画的新字比 PAL 主机来得及画的还多，偶尔会留下一个错误图块。龙珠英雄只确认能到发行商的“输入代码”画面，代码在说明书里。
- Vs. 街机：单主机的游戏能玩（试过《忍者茶茶丸》《Star Luster》《TKO Boxing》三个），双主机的 DualSystem 和街机光枪不支持。PlayChoice-10 的文件按里面的普通游戏运行。
- 268 号芯片只用三个游戏、两种板子试过，其余按资料实现，靠单元测试验证。
- UNROM 512（30 号，只有自制游戏用）：把进度写进卡带闪存的游戏存不了档，还可能一直等下去。带电池的 CHR 内存，只有唯一用到它的商业卡带（RacerMate）会存。
- 卡带芯片的支持靠单元测试、测试 ROM 和上面的启动检查验证，不等于每个游戏都玩过。
- 2000 年的演示程序 `Stars SE` 会卡住：它的音乐代码在 APU 帧中断挂起时执行了 `CLI`，而中断处理程序从不清除中断。
  任何正确实现了帧中断的模拟器都会这样，这是该演示程序自身的问题。

## 🎮 怎么玩

**网页版：** 打开 **<https://congyuemao.github.io/claude-nes/>**（最新代码通过全部测试后自动更新），点 **Play Star Basket** 直接玩《接星星》，
或者打开、拖入 `.nes`、`.fds`、`.zip` 文件。手机上画面下方有触屏手柄，全屏时也在：十字键可以滑动换方向，按四角是斜方向，按 B 和 A 中间等于同时按。

**桌面版：** 从 [Releases](https://github.com/congyuemao/claude-nes/releases) 下载 Windows、macOS、Linux 版直接运行，
或者 `cargo run --release -p nes-desktop -- 游戏.nes`，也可以把游戏拖进窗口。

| | 桌面版 | 网页版 |
|---|---|---|
| 十字键 / A / B | 方向键 / <kbd>X</kbd> / <kbd>Z</kbd> | 方向键或 WASD / <kbd>X</kbd> 或 <kbd>K</kbd> / <kbd>Z</kbd> 或 <kbd>J</kbd> |
| Start / Select | <kbd>回车</kbd> / <kbd>Shift</kbd> | <kbd>回车</kbd> / <kbd>Shift</kbd> |
| 2P | <kbd>I</kbd><kbd>J</kbd><kbd>K</kbd><kbd>L</kbd>、<kbd>N</kbd> / <kbd>M</kbd>、<kbd>空格</kbd>、右 <kbd>Ctrl</kbd>，或第二个手柄 | 第二个手柄 |
| 暂停 / 复位 / 快进 | <kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> / 按住 <kbd>Tab</kbd> | <kbd>P</kbd> / <kbd>Ctrl</kbd>+<kbd>R</kbd> / 按住 <kbd>Tab</kbd>（最多 4 倍，静音） |
| 即时存档 / 读档 | <kbd>F5</kbd> / <kbd>F8</kbd>，数字键 <kbd>1</kbd>–<kbd>4</kbd> 选槽，存为 `<rom>.state<N>` | <kbd>F5</kbd> / <kbd>F8</kbd>，每个游戏在浏览器里一个槽 |
| 搬存档 | 存档就在游戏文件旁边；把 `.sav` 或 `.state1` 拖进窗口即可导入 | “存档带着走”一栏：导出、导入，或者把文件拖进网页 |
| 光枪 / 打砖块旋钮 | <kbd>F6</kbd> 切换 2 号接口，鼠标瞄准或转动，点击开火 | “输入”菜单，鼠标或触屏瞄准、转动 |
| Family BASIC 键盘 | 需要它的游戏会自动接上，直接打字；<kbd>F12</kbd> 换回普通按键 | 同样自动接上；按 <kbd>Esc</kbd> 离开画面 |
| Vs. 街机游戏 | Select 投币，Start 开始 | 一样 |
| 磁盘换面 | <kbd>F7</kbd> | “换面”按钮 |
| NTSC 滤镜 | <kbd>F9</kbd> | “显示 → NTSC filter（CRT 滤镜）” |
| 全屏 | <kbd>F11</kbd> 或 <kbd>Alt</kbd>+<kbd>回车</kbd> | 全屏按钮 |

**存档带着走：** 网页版能导出两种文件，名字跟着游戏走：当前这一刻的进度（`游戏.nes.state1`）和游戏自己存的档（`游戏.nes.sav`）。
放到游戏文件旁边，桌面版就能认出来：`.sav` 开游戏时自动读，`.state1` 按 <kbd>F8</kbd> 读。反过来，在网页上打开同一个游戏，把桌面版的存档拖进页面就行。
别的游戏的、损坏的、更新版本才有的即时存档，以及别的磁碟的存档，都会被拒绝，不影响正在玩的进度。
卡带的 `.sav` 里没有写它属于哪个游戏，所以会照收，原来那份存档会留着。
除了磁碟机游戏，`.sav` 大多数模拟器也能读（很多要求文件名是 `游戏.sav`）。

**存档不会被悄悄覆盖。** 不管什么取代了一份存档，原来那份都留着：

| | 桌面版（在游戏旁边） | 网页版（在“之前的存档”里） |
|---|---|---|
| 同一个游戏开了两份 | 先存的用 `游戏.nes.sav`，另一个提示一次，改存到 `游戏.nes (copy 1).sav` | 两份都留着，页面问你接下来用哪份 |
| 导入存档 | 旧的留成 `游戏.nes.sav.bak`、`.bak2`…… | 列表里 |
| 读取即时存档，把较旧的游戏内存档带了回来 | `游戏.nes (replaced 1).sav`，1 最新，留 5 份 | 列表里 |
| <kbd>F5</kbd> 盖掉一份即时存档 | 不是这个窗口存的，会留成 `游戏.nes.state1.bak` | 列表里 |
| 存不进去（磁盘满、文件夹只读、浏览器禁用存储） | 弹出提示，每 10 秒再试一次；退出时换个名字另存一份，实在不行就存到“文档” | 页面提示，每次自动存档时再试 |

想接着玩其中一份：桌面版打开游戏后把文件拖进窗口，网页版点“恢复”。网页列表里每个游戏最多留 10 份游戏内存档、5 份即时存档。
v0.4.0 及以前的版本不懂这些：旧版和新版同时开着同一个游戏时，旧版仍然会不看就写。

即时存档使用 CNES v4 格式，新版能读旧版的存档（v2、v3），但 v0.3.0 及以前的版本打不开新存档。桌面版如果还要换回旧版玩，请存到另一个槽位（1–4）；
网页版每个游戏只有一个即时存档，网站上的各个版本共用，在新版里存档会覆盖旧版页面要读的那一份。电池存档格式不变，但有些卡带现在会存下全部内存：iNES 1.0 文件头的 MMC5 和 Datach（v0.4.0 起），以及四个 MMC1 游戏（《最终幻想 I·II》、两个版本的《Best Play 职业棒球 Special》、《Dezaemon》，v0.5.0 起）。
它们以前较短的存档照样能读，不过新存档在 v0.3.0 的网页上读不了。
v0.5.0 能读 v0.2.0 到 v0.4.0 的即时存档，只有三个带保护芯片的街机游戏除外，它们在旧版里本来就没法玩。
反过来，v0.4.0 也能读 v0.5.0 的，除非那个游戏多了内存、键盘或街机柜，或者磁碟中间有一面读不出来。

**FDS 磁碟机游戏**（`.fds`）：磁碟机的 BIOS 属于任天堂，不随本项目提供。把你自己的 `disksys.rom`（8 KB）放在游戏旁边或 `claude-nes` 旁边即可；
网页版第一次会请你选择一次，之后浏览器会记住，也可以随时更换或移除。盘面会自动更换：游戏一直查看驱动器时，模拟器先在旁边运行的一份副本里试着换盘，确认游戏确实在等另一面，才真的更换。可能要等几秒，按 <kbd>F7</kbd> 或点“换面”可以马上换。
游戏存档写在磁盘上，桌面版保存为 `<游戏>.fds.sav`，网页版保存在浏览器里。带和不带文件头的两种 `.fds` 是同一张磁碟：即时存档通用；在网页版里，没有存档的那个会从另一个的存档接着玩，两个都有时，对方的新进度会出现在“之前的存档”里。

**NTSC 滤镜：** 红白机的彩色信号相位每帧在两个值之间交替，滤镜画面的彩色纹路因此每秒翻 30 次；显像管电视前人眼会把它们混在一起，液晶屏上则会抖。
所以桌面版和网页版都把每一帧和上一帧的相位混合后显示，画面是稳的。`nes-headless shot --ntsc` 仍然输出单帧的原始信号。

## ⭐ 内置游戏《接星星》（Star Basket）

为了让网页版不用自带游戏文件也能直接玩，Claude 还从零写了一款原创红白机游戏：[games/star-basket](../games/star-basket)。
玩法是用篮子接住天上掉下的星星、躲开陨石，一共九关，越往后掉得越快。游戏有标题画面（中文标题“接星星”是手绘的像素字）、
自己作曲的背景音乐和音效、断电不丢的最高分记录（电池存档）、暂停，以及街机式的演示模式：
在标题画面不按键等十几秒，会由自动驾驶程序代玩一局。

里面的一切都是为这个仓库新做的：6502 汇编写的游戏程序、像素画和字体、画面布局、乐曲，
以及把它编译成 ROM 的小型 6502 汇编器。重新构建只需要 Python（`python games/star-basket/build.py`）。
GitHub Actions 每次都会从源码重新构建，核对结果与仓库里的 ROM 逐字节一致，
再用画面校验和回放演示模式和一局脚本操作（`tests/games.txt`）。这些检查不计入精度成绩单。

## 🏗️ 代码结构

```mermaid
flowchart LR
    desktop["nes-desktop<br/>SDL3 桌面版"] --> core
    web["nes-web<br/>WebAssembly 网页版"] --> core
    headless["nes-headless<br/>考卷 · 截图 · 批量扫描"] --> core
    core["nes-core<br/>CPU · PPU · 总线 · DMA<br/>载入游戏"] --> apu["nes-apu<br/>声音"]
    core --> cart["nes-cart<br/>ROM 文件头 · 124 种芯片<br/>FDS 磁碟机"]
```

| 模块 | 内容 |
|---|---|
| `nes-core` | 2A03 CPU（总线周期精确）、2C02 PPU（像素点精确）、主时钟、OAM/DMC DMA、即时存档、手柄等外设、NTSC 解码，以及 `load_game`：三个前端都通过它把游戏文件变成运行中的主机 |
| `nes-apu` | APU 各声道、帧计数器、DMC、非线性混音、重采样 |
| `nes-cart` | iNES / NES 2.0 文件头解析、换页、各种卡带芯片、扩展音源、FDS 磁碟机 |
| `nes-headless` | 测试 ROM 评分和考卷合集、nestest、AccuracyCoin、截图、文件夹批量扫描、调试跟踪 |
| `nes-desktop` | SDL3 桌面版 |
| `nes-web` | WebAssembly 网页版（不用 wasm-bindgen，纯 C 接口） |

`games/star-basket` 是内置游戏、它的美术和音乐生成脚本以及汇编器。

<details>
<summary><b>为什么能又准又快</b></summary>

最简单的精确做法是齐步走：CPU 每走一个周期，画面芯片跟着走三个点，声音芯片走一格。v0.3.0 及以前就是这样。
现在允许某个部件先落在后面，前提是谁也看不出来。

- **画面芯片等有人看时再补画**：CPU 读写它的寄存器、写卡带、垂直消隐开始或结束的时候。补画时一次画一整块图块；如果 CPU 在一行中间改了东西，那附近就退回逐点画。
- **卡带自己申报需要什么**（`Mapper::hooks`）。大多数卡带没有中断计数器和音源，不必每个周期都去问。MMC3 靠盯着画面芯片的地址线数行数，它会报告“最早还要数几行才可能中断”，画面芯片在那之前赶上就行。
- **声音芯片跳过只是在倒数的周期。**

“谁也看不出来”是测出来的，不是想当然。单元测试让每条捷径和老老实实逐点跑的版本对拍，在随机时刻随机改寄存器，比较全部内部状态；每种卡带芯片还各有随机生成的程序做同样的比较。
每次发布前还拿 2589 个游戏和上一版逐帧、逐个声音采样比对（卡带每个 10 秒、磁盘每个 20 秒，中途还几次把游戏通过存档搬到新开的主机上）。

</details>

## 🔬 复现

```sh
sh scripts/fetch-test-roms.sh
cargo build --release -p nes-headless
./target/release/nes-headless inputs tests/inputs.sha256       # 考卷是不是成绩单说的那些
./target/release/nes-headless inventory tests/suite.txt tests/tasvideos.txt
./target/release/nes-headless nestest test-roms/ntr/other/nestest.nes test-roms/ntr/other/nestest.log
./target/release/nes-headless suite tests/suite.txt
./target/release/nes-headless suite tests/tasvideos.txt
./target/release/nes-headless accuracycoin test-roms/accuracycoin/AccuracyCoin.nes tests/accuracycoin_tests.tsv
# 内置游戏：从源码重新构建并核对，再回放它的检查
python games/star-basket/build.py --check
./target/release/nes-headless suite tests/games.txt
# 单元测试、网页版的单元测试，以及在真浏览器里试玩网页版（需要 Playwright）
cargo test --workspace
node --test web/tests/*.test.js
node scripts/build-web.mjs && cd web/e2e && npm ci && npx playwright install chromium && npm test && cd ../..
# 任意一个你自己的游戏文件夹（按文件头识别，文件名随意）：开机检查并保存截图
./target/release/nes-headless scan <folder> --frames 1800 --input "300=T;306=;600=T;606=;900=A;906=;1200=T;1206=" --shots shots/
```

不带参数运行 `nes-headless` 会列出全部命令，包括连续截图（`shot --every`）、录音存成 WAV 和指令跟踪。

测试 ROM 和游戏 ROM 的版权归各自作者所有，本仓库不包含任何第三方 ROM。
仓库里唯一的 ROM 是 `games/star-basket/star-basket.nes`，它是原创的，由旁边的源码构建。

**许可证：** MIT。
