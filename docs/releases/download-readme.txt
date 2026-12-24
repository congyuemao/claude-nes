claude-nes: a cycle-accurate NES / Famicom emulator written by Claude (AI)
claude-nes：由 AI（Claude）编写的周期级精确红白机模拟器

https://github.com/congyuemao/claude-nes
Play in a browser / 在线试玩: https://congyuemao.github.io/claude-nes/

FILES / 文件
  claude-nes (.exe)     Desktop player. Start it, then drop a .nes file onto the window,
                        or start it with a file: claude-nes game.nes
                        桌面版。打开后把 .nes 文件拖进窗口，或用命令行 claude-nes 游戏.nes 启动。
  nes-headless (.exe)   Command-line runner: test ROMs, screenshots, checking a folder of ROMs.
                        See "Reproduce" in the repository README.
                        命令行工具：跑测试 ROM、截图、批量检查一个文件夹里的游戏，用法见仓库 README。
  star-basket.nes       Star Basket (接星星), an original game written for this project. Try it first.
                        本项目自制的原创游戏，可以先拿它试玩。

KEYS / 按键
  D-pad 方向      Arrow keys 方向键
  A / B           X / Z
  Start / Select  Enter / Shift
  Pause 暂停       P
  Reset 重置       Ctrl+R
  Fast-forward    Tab
  Save / Load     F5 / F8   (slot 1-4: number keys 数字键选存档位)
  Port 2 device   F6        (controller, Zapper light gun, Arkanoid paddle, Family BASIC keyboard
                             手柄/光枪/打砖块旋钮/BASIC 键盘)
  Type 打字        F12       (your keys go to a Family BASIC game, or back to the player
                             键盘输入 Family BASIC 游戏，再按换回普通按键)
  Arcade 街机      Select drops a coin, Start begins (Vs. System games) Select 投币，Start 开始
  CRT filter      F9
  Disk side 换面   F7        (Famicom Disk System; sides also change automatically 也会自动换面)
  Gamepads 手柄    standard gamepads work for players 1 and 2

SAVES / 存档
  Saves are kept next to the game: game.nes.sav (what the game saved) and game.nes.state1 to
  .state4 (F5 / F8). The browser player exports and imports the same files: put its export next
  to the game, or drop a save onto the window while the game is open.
  存档就在游戏文件旁边：游戏.nes.sav 是游戏自己存的，游戏.nes.state1 到 .state4 是 F5 / F8 存的。
  网页版导出、导入的是同样的文件：把导出的存档放到游戏旁边，或者开着游戏时把存档拖进窗口。

  Nothing is overwritten silently. You may also find: "game.nes (copy 1).sav" (the same game was
  open twice, or the usual file could not be written), "game.nes (replaced 1).sav" to 5 (in-game
  saves that a loaded state replaced, 1 is the newest), game.nes.sav.bak (before an import) and
  game.nes.state1.bak. To go on from one, open the game and drop that file onto the window.
  存档不会被悄悄覆盖，所以旁边还可能有："游戏.nes (copy 1).sav"（同一个游戏开了两份，或原文件写不进去）、
  "游戏.nes (replaced 1).sav" 到 5（读档时被替换的游戏内存档，1 最新）、游戏.nes.sav.bak（导入之前的）和
  游戏.nes.state1.bak。想接着玩哪一份，打开游戏后把它拖进窗口。

UNSIGNED BINARIES / 未签名
  These files are built by GitHub Actions from the tagged source and are not code-signed.
  Windows may show SmartScreen: choose "More info" -> "Run anyway".
  macOS: right-click the file -> Open, or run: xattr -d com.apple.quarantine claude-nes
  这些程序由 GitHub Actions 从对应版本的源码自动编译，没有代码签名。
  Windows 若弹出 SmartScreen，点"更多信息" -> "仍要运行"。
  macOS 请右键 -> 打开，或在终端执行上面的 xattr 命令。

No commercial games are included. Use your own cartridge dumps.
不含任何商业游戏，请使用你自己的卡带镜像。

Famicom Disk System (.fds) games need the disk system BIOS, which is not included:
put your own disksys.rom (8 KB) next to claude-nes or next to the game.
磁碟机（.fds）游戏需要磁碟机 BIOS（不随附）：把你自己的 disksys.rom（8 KB）放在 claude-nes 或游戏旁边。

License: MIT (see LICENSE).
