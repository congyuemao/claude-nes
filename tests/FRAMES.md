# What the frame checksums stand for

Some test programs draw a picture and leave the judgement to a person. For those the lists record the CRC-32 of
a picture that somebody looked at once (tag `crc=`). Such a line proves that **the picture is still the one that was
looked at**. It is not independent evidence that a real console shows the same: nobody compared it with a
recording of the hardware. The reports count these lines apart ("compared with a picture we recorded"), and a
change of a checksum needs a new look at the picture and a reason, never just a new number.

How to read a line, and how to see a picture again:

- `300 crc=297:AAAAAAAA,300:BBBBBBBB` runs 300 frames and compares the pictures after frame 297 and after frame 300.
  `crc=BBBBBBBB` alone is the last frame.
- `nes-headless shot <rom> <frame> out.png` saves the picture after that many frames. Give it the line's `input=` (as
  `--input`, without the events after that frame) and `--ntsc` if the line has `ntsc`.
- Without `ntsc` the checksum covers 256x240 pixels as the console's own colour numbers (6 bits of colour and 3 of
  emphasis, 16 bits each, low byte first), before any palette or filter. A changed palette or filter does not show.
- With `ntsc` it covers the 512x240 RGBA output of our NTSC filter for this single frame.

All pictures were recorded with v0.4.0 or earlier and looked at one by one. The frames before the last one were
added after v0.4.0, recorded with the v0.4.0 release build.

| ROM | Input | Frames | What the picture has to show, and where that is documented | What the check can't see |
|---|---|---|---|---|
| `ntr/nmi_sync/demo_ntsc.nes` | none | 300, 301 | A short line drawn by timed writes, between two reference lines; its left edge starts exactly at the reference, and on every other frame one pixel later. `readme.txt`, "Demos" (drawing) and "NTSC Timing" (y=121, x=80 and 81). Both frames show exactly that. | Drift that starts later than frame 301 |
| `ntr/scanline/scanline.nes` (not scored) | none | 297, 298, 299, 300 | Three areas of text with an empty column at the right: stars there are errors. The text is in `scanline.asm`, label `text`. | See "Not scored" below |
| `ntr/scrolltest/scroll.nes` | right, stop, down, stop, left, stop, up, stop | 60, 110, 210, 270, 310, 360 | A map that scrolls in four directions above a fixed status panel; `scroll.s`, header and `steering` (controls). Frame 60 is the start, then one picture while moving in each direction, then at rest. No torn or wrong tiles, panel unchanged. Without input this ROM never scrolls. | Frames in between. Scrolling diagonally or past the end of the map: there the program itself takes longer than a frame and loses the panel for some frames |
| `ntr/dpcmletterbox/dpcmletterbox.nes` | right, down, left, up | 60, 125, 195, 265, 335 | A window of text between two empty bands. The window scrolls, its edges stay where they are; `README.txt`, "How it works", and the text on screen. In all frames from 60 to 420 the edges are at lines 38 and 200. | That the real console puts the edges at the same lines |
| `ntr/exram/mmc5exram.nes` | none | 60, 120, 180, 240, 300 | Readable text with six moving colour bars, computed by code that runs from the MMC5's own RAM; the text in `mmc5exram.asm`, label `text`. The bars come from that code. | The exact lines the bars belong on |
| `ntr/full_palette/full_palette_smooth.nes` | none | 300, 301 | All colours in a clean grid, brightness changing gradually; header of `full_palette_smooth.s`. The two frames alternate, the edges differ by a pixel ("horizontal shaking" in the source). | Colours themselves (palette), the exact edge positions |
| `ntr/full_palette/flowing_palette.nes` | none | 300, 900, 1500, 2400 | Bands of all colours that stay nearly still for about 400 frames and then flow. There is no source or description of this one in the collection, only its name. | Whether the flow looks like this on a console; nothing documents it |
| `extra/full_nes_palette.nes` | none | 298, 299, 300 | All colours in a grid, the same technique as `full_palette.s`. Three pictures take turns, their edges differ by a pixel or two. | As above |
| `ntr/other/nestest.nes` | Start; and Start, Select, Start | 200; 400 | "OK" in front of every line of the menu, for the official and the unofficial opcodes; `nestest.txt`, about line 45. | Nothing important: the program judges, the checksum only reads its screen. `nes-headless nestest` compares every instruction |
| `ntr/ppu_read_buffer/test_ppu_read_buffer.nes` | none | 2400 | "Passed" at the bottom after a page of results; `readme.txt`. The ROM draws text with its own tiles, so the program can't read it as text. | As above |
| `ntr/PaddleTest3/PaddleTest.nes` | knob 100; then knob 197 with the button | 90; 240 | The number the knob was set to (64, C5 in hexadecimal), the marker at that place, green while the button is held; the text on screen. | Positions in between |
| `ntr/tvpassfail/tv.nes` | Start | 239, 240 | "PASS!" appears in the striped area, which only happens when colour and brightness interfere as in a composite signal; `README.txt`, "NTSC chroma/luma crosstalk". Checked in the output of the NTSC filter, in both phases of the colour carrier. | The exact colours of a television. The palette picture of the same frame shows only stripes, as the README says |
| `games/star-basket/star-basket.nes` | none | 600, 1200, 1800, 2600, 3400 | The title, then the demo in levels 1 to 4. Our own game: see its `README.md`. | Not an accuracy test |
| `games/star-basket/star-basket.nes` | a scripted round | 300, 600, 900 | The basket where the buttons moved it, one star caught. | Not an accuracy test |

## Not scored: `scanline.nes`

The program switches rendering, the pattern table and the scroll position in the middle of lines, and prints stars
where that happens at the wrong place. Our picture repeats every four frames, and none of the four is perfectly
clean:

- In one of them (298, and 302, 306, ...) three pixels of some stars show at the left edge of the first area.
- In the other three the column of stars is empty, but the bar left of it in the second area has gaps.

That can be right. The program waits for its interrupt in an endless loop, which moves all its switches by up to
three CPU cycles (nine pixels) from frame to frame, more than the space it has. The
[TASVideos table](https://tasvideos.org/EmulatorResources/NESAccuracyTests) lists two real Famicoms as failing this
test, next to emulators that pass it. But we have no recording of a console to compare the gaps with, so this proves
neither one nor the other, and both lists have it as an observation (`info`) with the checksums of the present state.
Up to v0.4.0 it was counted as passed after a look at frame 300 alone.

The collection's `test_roms.xml` has a picture hash for many of these ROMs, made with another emulator (NESICIDE).
How the picture was turned into bytes is not documented, so they are not used here.
