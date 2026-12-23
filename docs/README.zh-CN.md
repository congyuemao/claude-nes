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
<td align="center"><h2>231 / 231</h2>计分测试 ROM<br>（blargg 等）</td>
<td align="center"><h2>1921 / 1933</h2>正版卡带能进入<br>正常画面</td>
</tr>
</table>

## ✨ 亮点

- ⏱️ **周期级精确。** CPU 按总线周期、PPU 按像素点运行，共用一个主时钟，DMA 像真机一样“偷”周期：计分测试 ROM 231/231，AccuracyCoin 147/147。
- 🧩 **120 种卡带芯片，外加 FDS 磁碟机。** BootGod 卡带数据库里的芯片全部实现，从 NROM 到 MMC5；游戏要换盘面时会自动换。
- 🔊 **声音按真机校准。** 36 段测试音对照 NES-001 录音的平均相对电平误差为 4.4%，采用[带限降采样](audio-resampling.md)，还支持 FDS、VRC6、VRC7（FM 合成）、Sunsoft 5B、Namco 163、MMC5 扩展音源。
- 📺 **想要显像管味就有。** 模拟 NTSC 复合视频信号的解码；真机画面每秒 30 次的彩色纹路闪烁被混合掉，液晶屏上也是稳的。
- 🌐 **到处能跑。** 单文件网页版（WebAssembly，免安装），以及 Windows、macOS、Linux 桌面版。
- 💾 **存档带着走。** 在网页上玩到一半，导出存档，到桌面版接着玩，再带回来也行：两边用的是同一种文件。
- 🎮 **细节齐全。** 即时存档、电池存档、光枪和打砖块旋钮、双手柄、手机触屏按键、快进。
- 🔁 **每个数字都能复现。** 每次提交 GitHub Actions 都会重跑全部考卷，完整表格公开在运行摘要里。

<p align="center">
<img src="assets/crt.png" width="760" alt="《接星星》标题：左边是原始像素，右边是 NTSC 复合视频滤镜"><br>
<sub>左：原始像素；右：NTSC 复合视频滤镜（桌面版按 <kbd>F9</kbd>）。</sub>
</p>

## 🌙 一夜的故事

这是一个实验：AI 能不能写出“很难写对、但很容易检验”的软件？红白机模拟器两样都占：
有成千上万个测试 ROM 给它打分，随便拿个游戏一跑，好不好一眼就能看出来。

| | |
|---|---|
| **2026-12-08 16:48 UTC** | GitHub 记录的建仓时间。 |
| **10 小时 53 分后** | **[v0.1.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.1.0)** 发布前的最后一次改动，作为“一夜版”固定下来，不再改动（[试玩](https://congyuemao.github.io/claude-nes/v0.1.0/)）。 |
| **再过约 8 小时** | **[v0.2.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.2.0)**：加上 FDS 磁碟机和正版游戏库成绩（[试玩](https://congyuemao.github.io/claude-nes/v0.2.0/)）。 |
| **再过约 15 小时** | **[v0.3.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.3.0)**：整理代码、方便以后维护，成绩不变，快了约 3%（[试玩](https://congyuemao.github.io/claude-nes/v0.3.0/)）。 |
| **再过约 14 天** | **[v0.4.0](https://github.com/congyuemao/claude-nes/releases/tag/v0.4.0)**：速度约为原来的三倍、成绩不变，存档可以在网页版和桌面版之间搬，去掉尖细杂音（[试玩](https://congyuemao.github.io/claude-nes/v0.4.0/)）。 |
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
| 测试 ROM 合集（blargg 等业内通用考卷） | **231 / 231 道计分考卷全部通过** | 共运行 232 个 ROM，其中 1 个噪声测试仅作参考 |
| [TASVideos NES 精度考卷清单](https://tasvideos.org/EmulatorResources/NESAccuracyTests)（156 个 ROM） | **本地 156 / 156** | 不是官方成绩。152 个按原来的方式判分；另外 4 个 `dmc_tests` 只发声音、自己不给结论，由[我们自定的波形标准](dmc-tests.md)判分，依据是 blargg 公开的真机实验。v0.3.0 及以前这 4 个算未通过 |
| AccuracyCoin（147 项硬件实测精度考卷，2025 年新出） | **147 / 147 满分** | 版本 `a4807f1`（2026-12-03），ROM SHA-1 `e7d784e0...` |
| Holy Mapperel（卡带芯片考卷：换页、存档 RAM、CHR、IRQ） | **40 / 40 全部通过** | v0.02 发布版的全部配置 |
| 声音和真机对比（volume_tests，36 个音） | 与 NES-001 真机录音相比，**各声道音量平均误差 4.4%** | 考卷自带的约 2010 年版本模拟器录音：FCEUX 9.5%，Nintendulator 17% |
| 卡带芯片覆盖 | **120 种，外加 FDS 磁碟机** | BootGod 卡带数据库（2017 快照）中 2028 条正版、121 条非授权卡带记录用到的所有芯片均已实现（100%），另有 V.R. Technology OneBus（NES 2.0 第 256 号）和 Bandai 卡拉 OK 录音棚（188 号）；注意“有芯片支持”不等于“每个游戏都验证过”，见局限说明 |
| **红白机正版游戏库**（项目发起人自己下载的 1251 个游戏的公开合集：1933 个卡带文件、264 个磁碟机磁盘；不在本仓库里） | **卡带 1921 / 1933、磁盘 259 / 264 能进入看起来正常的画面** | 卡带每个跑 30 秒、磁盘每个跑 2 分钟，按脚本按 Start/A，逐张人眼查看最后的截图（三个助手分担，被标出的全部再复查）。磁盘自动换面。只检查能否启动和前几个画面，不是通关。没过的列在局限说明里 |
| **392 个汉化版商业游戏**（项目发起人自己下载的公开合集，不在本仓库里） | **389 / 392 能进入看起来正常的画面** | 每个游戏跑 30 秒，按脚本按 Start/A，然后逐张人眼查看截图。这只检查能否启动、前几个画面是否正常，不是完整通关。没过的 3 个列在局限说明里 |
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
| DMC 缓冲保留、延迟、状态轮询与中断 | 全部通过，按[我们自定的波形标准](dmc-tests.md)判分，依据是 blargg 公开的真机实验 |
| 各声道音量和真机录音对比（volume_tests） | 通过（平均误差 4.4%，标准是 6% 以内） |
| DMA（精灵 DMA 与 DMC DMA 冲突、读寄存器时的 DMA） | 全部通过 |
| 手柄：read_joy3（程序模拟按键）、打砖块旋钮 PaddleTest3（程序模拟转动旋钮） | 全部通过 |
| MMC3 / MMC3A / MMC6 中断 | 全部通过 |
| 画面类演示（nmi_sync、scanline、滚屏、调色板、dpcmletterbox、mmc5exram、nestest 菜单、开 NTSC 滤镜的 tvpassfail） | 全部通过：先对照每个 ROM 的说明用眼睛核对最终画面，再用画面校验码锁定 |
| Holy Mapperel 卡带考卷（40 种配置） | 全部通过 |

不计分的考卷及原因：

- `apu_mixer/noise`：按设计噪音会渐强渐弱，其他混音考卷用的“两声提示音之间应当安静”的测量方法不适用。

评分方式全部公开，不靠主观判断：ROM 自带结果码（blargg 的 `$6000` 协议）或屏幕上的结论文字；
只打印数值的 ROM 对照其源码里写明的正确值（[tests/suite.txt](../tests/suite.txt) 中的 `accept=`）；
DMC、混音和音量考卷用音频实测；只有画面输出的 ROM 用眼睛核对后记录的画面校验码。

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
GxROM 和 BNROM 不做总线冲突。NES 2.0 文件头仍然严格按真机行为。MMC1 的 SUROM 外层换页现在只用于 512 KB 的游戏：
256 到 512 KB 之间的大小只有扩容改版才有，它们需要把文件里真正的最后一页固定在 `$C000`。
上面所有精度成绩都没有变化。在这 392 个游戏上，最初那个“10 秒开机检查”从 372 个提高到 386 个。

正版游戏库又暴露出一批 iNES 1.0 文件头描述不了的卡带。同样只对 iNES 1.0 生效，精度成绩不变，392 个汉化游戏的截图也一张没变：
Bandai 16 号根据游戏发出的第一个字节分辨 X24C01 和 24C02 存档芯片，芯片数据线按开漏（线与）处理，CHR RAM 的卡带识别为 153 号或 157 号（Datach）；
没写子型号的 VRC2/VRC4 存档 RAM 始终可用，接线方式由第一次写图块寄存器的地址判定；写 `$C000-$FFFF` 的 33 号卡带是 TC0690（48 号）；
没有电池的 MMC1 不理会 MMC1B 的“关闭 RAM”位（早期的 MMC1A 没有这一位）。另外还有：8 KB 程序的 NROM、写成 3 号的防拷 CNROM（185 号）、
带“四屏”位的 88 号按 154 号处理、Irem G-101 的工作 RAM、写 `$6000` 的 66 号按 Jaleco 140 号处理、《Nantettatte!! Baseball》子卡带（144 KB 的 68 号）、
153 号存档 RAM 开机为 `$FF`，以及一条数据库记录（《Family Circuit '91》是 Namco 175）。文件头没写制式时，文件名带“(E)”“(Europe)”之类欧版标记的按 PAL 运行（FCEUX 也这么做），合集里有 214 个这样的文件。

</details>

### 已知局限（照实说明）

- 本仓库不包含任何商业游戏。正版游戏库只检查了能否启动，没有通关。进不了正常画面的卡带：3 个街机 Vs. 版（《忍者茶茶丸》《Star Luster》《TKO Boxing》，暂不支持）、
  4 个近年复刻版（268 号板上的《Holy Diver》《Metal Storm》《帝国反击战》，以及 Switch 版《忍者茶茶丸》，这些板子当年并不存在；它们的原版卡带都能玩）、
  《Minna no Taabou》PRG0 版（第一帧依赖开机内存不是全零，PRG1 版正常）、《Family Basic》《Playbox Basic》（在等键盘，键盘未模拟）、2 个坏档。
  《打砖块2》只用普通手柄试过，没接旋钮。磁盘：《Baltron》会卡死，《Exciting Billiard》选完模式后黑屏，《Doremikko》和《Time Twist》（2 个文件）
  等待的换盘自动逻辑做不到，需要按 F7 或点“换面”。
- 上面那 392 个汉化版，其中 3 个没过。两个依赖老模拟器的不准确之处，放到真机上也会出错：超级贪吃蛇读手柄时用 `$4016,X` 误把 APU 帧中断打开，
  而且要求 MMC3 扫描线计数器在两个图案表都在 `$0000` 时照样计数；龙珠英雄的汉化补丁在垂直消隐开始 14 行后才打开 NMI，
  真机会立刻触发中断，而这时补丁自己的存储页正被换在里面。第三个吞食天地2（640 KB）能显示中文，但画面上有散落的错误图块。
  除此之外，卡带芯片的支持靠单元测试、测试 ROM 和可自由分发的自制游戏验证。
- 暂不支持 Vs. System、PlayChoice-10。
- 2000 年的演示程序 `Stars SE` 会卡住：它的音乐代码在 APU 帧中断挂起时执行了 `CLI`，而中断处理程序从不清除中断。
  任何正确实现了帧中断的模拟器都会这样，这是该演示程序自身的问题。

## 🎮 怎么玩

**网页版：** 打开 **<https://congyuemao.github.io/claude-nes/>**（每次推送后自动用最新代码重新构建），点 **Play Star Basket** 直接玩《接星星》，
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
| 磁盘换面 | <kbd>F7</kbd> | “换面”按钮 |
| NTSC 滤镜 | <kbd>F9</kbd> | “显示 → NTSC filter（CRT 滤镜）” |
| 全屏 | <kbd>F11</kbd> 或 <kbd>Alt</kbd>+<kbd>回车</kbd> | 全屏按钮 |

**存档带着走：** 网页版能导出两种文件，名字跟着游戏走：当前这一刻的进度（`游戏.nes.state1`）和游戏自己存的档（`游戏.nes.sav`）。
放到游戏文件旁边，桌面版就能认出来：`.sav` 开游戏时自动读，`.state1` 按 <kbd>F8</kbd> 读。反过来，在网页上打开同一个游戏，把桌面版的存档拖进页面就行。
别的游戏的存档、损坏的存档、更新版本才有的存档都会被拒绝，不影响正在玩的进度。导入会替换 `.sav` 时，桌面版先把旧的留成 `.sav.bak`，网页版会先问你。
除了磁碟机游戏，`.sav` 大多数模拟器也能读（很多要求文件名是 `游戏.sav`）。

即时存档使用 CNES v4 格式，新版能读旧版的存档（v2、v3），但 v0.3.0 及以前的版本打不开新存档。桌面版如果还要换回旧版玩，请存到另一个槽位（1–4）；
网页版每个游戏只有一个即时存档，网站上的各个版本共用，在新版里存档会覆盖旧版页面要读的那一份。电池存档格式不变，但有两类卡带现在会存下全部内存（iNES 1.0 文件头的 MMC5，以及 Datach）：
它们以前较短的存档照样能读，不过新存档在 v0.3.0 的网页上读不了。

**FDS 磁碟机游戏**（`.fds`）：磁碟机的 BIOS 属于任天堂，不随本项目提供。把你自己的 `disksys.rom`（8 KB）放在游戏旁边或 `claude-nes` 旁边即可；
网页版第一次会请你选择一次，之后浏览器会记住。游戏要求换面时会自动换（BIOS 检查盘面时自动插入对应的一面；游戏等待换盘时自动弹出再插入）。
游戏存档写在磁盘上，桌面版保存为 `<游戏>.fds.sav`，网页版保存在浏览器里。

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
    core --> cart["nes-cart<br/>ROM 文件头 · 120 种芯片<br/>FDS 磁碟机"]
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

“谁也看不出来”是测出来的，不是想当然。单元测试让每条捷径和老老实实逐点跑的版本对拍，在随机时刻随机改寄存器，比较全部内部状态。
发布前还拿 2589 个游戏和改动前的版本逐帧、逐个声音采样比对（卡带每个 10 秒、磁盘每个 20 秒，中途还几次把游戏通过存档搬到新开的主机上）。

</details>

## 🔬 复现

```sh
sh scripts/fetch-test-roms.sh
cargo build --release -p nes-headless
./target/release/nes-headless nestest test-roms/ntr/other/nestest.nes test-roms/ntr/other/nestest.log
./target/release/nes-headless suite tests/suite.txt
./target/release/nes-headless suite tests/tasvideos.txt
./target/release/nes-headless accuracycoin test-roms/accuracycoin/AccuracyCoin.nes tests/accuracycoin_tests.tsv
# 内置游戏：从源码重新构建并核对，再回放它的检查
python games/star-basket/build.py --check
./target/release/nes-headless suite tests/games.txt
# 任意一个你自己的游戏文件夹（按文件头识别，文件名随意）：开机检查并保存截图
./target/release/nes-headless scan <folder> --frames 1800 --input "300=T;306=;600=T;606=;900=A;906=;1200=T;1206=" --shots shots/
```

不带参数运行 `nes-headless` 会列出全部命令，包括连续截图（`shot --every`）、录音存成 WAV 和指令跟踪。

测试 ROM 和游戏 ROM 的版权归各自作者所有，本仓库不包含任何第三方 ROM。
仓库里唯一的 ROM 是 `games/star-basket/star-basket.nes`，它是原创的，由旁边的源码构建。

**许可证：** MIT。
