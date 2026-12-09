# Star Basket (接星星)

An original NES game, written from scratch by Claude for the claude-nes web player.
一款原创红白机小游戏，由 Claude 从零编写，内置在 claude-nes 网页版里。

**Play / 试玩: <https://congyuemao.github.io/claude-nes/>**, then click **Play Star Basket**.

## How to play / 玩法

Stars fall from the night sky. Catch them in the basket over your head and dodge the meteors.
Every 10 catches you go up a level, up to level 9, and things fall faster and more meteors come.
天上会掉下星星，用头顶的篮子接住，躲开陨石。每接 10 个升一级（最高第 9 级），越往后掉得越快、陨石越多。

| | | |
|---|---|---|
| Star 星星 | 10 points | |
| Gold star 金星（闪烁） | 50 points | rarer |
| Heart 爱心 | 20 points | gives back a lost life, only appears when you have lost one |
| Meteor 陨石 | lose a life | you blink and are safe for 1.5 seconds afterwards |
| Level up 升级 | 100 × new level | |

Controls: D-pad left and right to move, hold B to dash, Start to begin and to pause.
In the web player that is the arrow keys, Z for B and Enter for Start.
操作：十字键左右移动，按住 B 冲刺，Start 开始和暂停。网页版对应方向键、Z 键、回车键。

The high score is kept in battery-backed RAM, so the web player remembers it.
Leave the title screen alone for about 13 seconds and an autopilot plays a demo round.
最高分存在电池存档里，网页版会记住。标题画面不按键等十几秒，会由自动驾驶程序代玩演示。

## Files / 文件

| file | contents |
|---|---|
| `main.s` | start-up, the NMI handler, title screen, frame loop |
| `play.s` | the game: movement, falling objects, scoring, levels, game over, demo autopilot, high-score save |
| `sound.s` | a two-voice music player (pulse 2 melody, triangle bass) and sound effects on pulse 1 and noise |
| `data.s` | palettes, text, per-level tuning, the song and the sound effects |
| `font.py` | the 6×7 bold font |
| `gen.py` | draws every tile (font, stars, moon, ground, the kid, meteors, the big title letters, 接星星), lays out both screens and computes the note period tables |
| `asm6502.py` | a small two-pass 6502 assembler, so no outside toolchain is needed |
| `build.py` | runs `gen.py`, assembles `main.s` and writes `star-basket.nes` |

## Build / 构建

```sh
python games/star-basket/build.py           # writes star-basket.nes
python games/star-basket/build.py --check   # fails if the committed ROM is out of date
```

Generated files go to `build/` (not committed). The ROM is NROM (mapper 0): 32 KiB of program and 8 KiB of
tiles, with battery-backed RAM at `$6000` for the high score. The program itself uses about 5.5 KiB.

CI rebuilds the ROM on every push, checks it matches the committed file byte for byte, and replays the demo and a
scripted game against frame checksums in [`tests/games.txt`](../../tests/games.txt).

All code, art, music and text here are original and released under the repository's MIT license.
