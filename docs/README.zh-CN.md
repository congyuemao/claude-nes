# claude-nes（中文说明）

一个**由 AI 从零编写**的周期级精确红白机（NES / Famicom）模拟器，用 Rust 写成。
架构设计和 CPU、PPU、总线时序、测试框架由 Claude（Anthropic）编写；APU、大部分卡带芯片、
桌面版和网页版由 OpenAI Codex 作为助手编写，Codex 还做了一轮独立代码审查，问题均已修复。
整个项目在 2026-12-09 一夜之间完成。

## 成绩单

所有数字都可以复现：任何人克隆仓库后运行 `scripts/fetch-test-roms.sh` 和下面的命令即可得到同样结果；
GitHub Actions 在每次提交时自动重跑，完整表格公开在每次运行的摘要里。**没通过的项目照实列出，不隐藏。**

| 考核 | 结果 | 说明 |
|---|---|---|
| nestest（CPU 全部官方 + 非官方指令） | **8991 / 8991 行完全一致**，连每条指令的周期数都一致 | 与标准日志逐行对比 |
| 测试 ROM 合集（blargg 等业内通用考卷） | **157 / 157 道计分考卷全部通过** | 共运行 165 个 ROM，分类见下 |
| Holy Mapperel（卡带芯片考卷：换页、存档 RAM、CHR、IRQ） | **40 / 40 全部通过** | v0.02 发布版的全部配置 |
| AccuracyCoin（147 项硬件实测精度考卷，2025 年新出） | **133 / 147** | 版本 `a4807f1`；剩余 14 项见下 |
| 卡带芯片覆盖 | **108 种以上** | 覆盖 BootGod 卡带数据库中 **99.8%** 的正版卡带记录（2028 条中的 2024 条，按游戏算 2286 个中的 2282 个）；非授权卡带 90.9% |
| 日版扩展音源 | VRC6、VRC7（FM 合成）、Sunsoft 5B、Namco 163、MMC5 | |
| 速度 | 本机约 350 帧/秒，浏览器（WebAssembly）约 236 帧/秒 | 实时速度为 60 帧/秒 |

### 不计分的考卷及原因

- `dmc_tests` 4 个、`dmc_dma_during_read4` 中的 2 个：这些 ROM 只打印数值，本身没有对错标准。
- `6-MMC3_alt`、`5.MMC3_rev_A`：考的是老版 MMC3A 芯片，和新版 MMC3B/C 的行为互斥，任何模拟器都不可能同时通过；
  对应新版的考卷我们全部通过。文件头标明 MMC3A（NES 2.0 子类型 4）时会使用老版行为。

### AccuracyCoin 还没通过的 14 项

全部是 2025 年才被研究清楚的 PPU 内部微观行为：`$2002 flag timing`、`Arbitrary sprite zero`（OAM 错位情形）、
`Misaligned OAM behavior`、`OAM corruption`、`$2004 stress`、`$2007 stress`、`Stale BG shift registers`、
`BG serial in`、`ALE + read`、`Hybrid addresses`、`Sprites on scanline 0`、`Stale sprite shift registers`、
`Frozen OAM2 increment`、`Misaligned OAM2 address`。

### 已知局限（照实说明）

- 作者手上没有商业游戏 ROM，所以卡带芯片的支持是通过单元测试、测试 ROM 和可自由分发的自制游戏验证的，
  **不是**逐个玩商业游戏验证的。
- 暂不支持 FDS 磁碟机、Vs. System、PlayChoice-10。
- 暂无即时存档。
- 2000 年的演示程序 `Stars SE` 会卡住：它的音乐代码在 APU 帧中断挂起时执行了 `CLI`，而中断处理程序从不清除中断。
  任何正确实现了帧中断的模拟器都会这样，这是该演示程序自身的问题。

## 怎么玩

- **桌面版**：`cargo run --release -p nes-desktop -- 游戏.nes`，或者把 ROM 拖进窗口。
  方向键 = 十字键，X = A，Z = B，回车 = Start，Shift = Select，P = 暂停，Ctrl+R = 复位，按住 Tab = 快进。
- **网页版**：`node scripts/build-web.mjs`，然后用任意静态服务器打开 `dist/web/`，或直接打开 `dist/web-single/index.html`。
  支持拖入 .nes / .zip、键盘、手柄和手机触屏按键，电池存档保存在浏览器本地。

测试 ROM 和游戏 ROM 的版权归各自作者所有，本仓库不包含任何 ROM。
