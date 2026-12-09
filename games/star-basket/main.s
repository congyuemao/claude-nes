; Star Basket - an original NES game written for claude-nes.
; Catch the falling stars with your basket and dodge the meteors.
; NROM (mapper 0), 32 KiB PRG, 8 KiB CHR, battery-backed high score.
; Build with build.py, which needs only Python.

.include "build/constants.inc"

PPUCTRL   = $2000
PPUMASK   = $2001
PPUSTATUS = $2002
OAMADDR   = $2003
PPUSCROLL = $2005
PPUADDR   = $2006
PPUDATA   = $2007
OAMDMA    = $4014
JOY1      = $4016
oam       = $0200
SRAM      = $6000

BTN_A      = $80
BTN_B      = $40
BTN_SELECT = $20
BTN_START  = $10
BTN_UP     = $08
BTN_DOWN   = $04
BTN_LEFT   = $02
BTN_RIGHT  = $01

ST_TITLE = 0
ST_PLAY  = 1
ST_OVER  = 2

OBJ_STAR   = 1
OBJ_GOLD   = 2
OBJ_HEART  = 3
OBJ_METEOR = 4
MAX_OBJ    = 6
MAX_SPK    = 4

PLAYER_Y = 192          ; top of the kid's 16x16 sprite
GROUND_Y = 202          ; objects at or below this line have landed

.zp tmp, 4
.zp ptr, 2
.zp nmi_ready
.zp frame
.zp ppuctrl_s
.zp ppumask_s
.zp vbuf_len
.zp pad
.zp pad_prev
.zp pad_new
.zp state
.zp timer
.zp seed, 2
.zp px
.zp pdir                ; $40 (horizontal flip) when walking left
.zp pstep               ; walk animation counter, 0 when standing
.zp pinv                ; frames of blinking after a meteor hit
.zp lives
.zp level
.zp caught              ; catches since the last level-up
.zp spawn_t
.zp fall_lo
.zp fall_hi
.zp paused
.zp twinkle
.zp demo                ; 1 while the autopilot plays
.zp idle                ; 256-frame periods without input
.zp score_dirty         ; redraw the score once at the end of the frame
.zp score, 6            ; one decimal digit per byte, most significant first
.zp hiscore, 6
.zp mus_on
.zp mus_p0, 2
.zp mus_p1, 2
.zp mus_t0
.zp mus_t1
.zp sfx_p, 2
.zp sfx_on
.zp sfx_hi
.zp nse_p, 2
.zp nse_on

.ram vbuf, 96           ; VRAM updates for the next vblank: hi, lo, len, bytes...
.ram obj_type, MAX_OBJ
.ram obj_x, MAX_OBJ
.ram obj_y, MAX_OBJ
.ram obj_sub, MAX_OBJ
.ram obj_tile, MAX_OBJ
.ram obj_attr, MAX_OBJ
.ram obj_alt, MAX_OBJ
.ram spk_t, MAX_SPK
.ram spk_x, MAX_SPK
.ram spk_y, MAX_SPK
.ram spk_a, MAX_SPK

.org $8000

reset:
  sei
  cld
  ldx #$40
  stx $4017
  ldx #$FF
  txs
  inx
  stx PPUCTRL
  stx PPUMASK
  stx $4010
  bit PPUSTATUS
@vb1:
  bit PPUSTATUS
  bpl @vb1
  txa
@clear:
  sta $00,x
  sta $0100,x
  sta $0300,x
  sta $0400,x
  sta $0500,x
  sta $0600,x
  sta $0700,x
  inx
  bne @clear
  jsr hide_sprites
@vb2:
  bit PPUSTATUS
  bpl @vb2
  lda #$0F
  sta $4015
  lda #$3F
  sta PPUADDR
  lda #$00
  sta PPUADDR
  ldx #0
@pal:
  lda palette,x
  sta PPUDATA
  inx
  cpx #32
  bne @pal
  lda #$AC
  sta seed
  lda #$E1
  sta seed+1
  jsr load_hiscore
  lda #$88              ; NMI on, sprites from $1000, background from $0000
  sta ppuctrl_s
  sta PPUCTRL
  jsr enter_title

main_loop:
  jsr read_pad
  lda state
  bne @not_title
  jsr title_update
  jmp @done
@not_title:
  cmp #ST_PLAY
  bne @over
  jsr play_update
  jmp @done
@over:
  jsr over_update
@done:
  jsr wait_frame
  jmp main_loop

nmi:
  pha
  txa
  pha
  tya
  pha
  lda nmi_ready
  beq @sound
  lda #0
  sta OAMADDR
  lda #>oam
  sta OAMDMA
  ldx #0
@entry:
  cpx vbuf_len
  bcs @flushed
  lda vbuf,x
  sta PPUADDR
  lda vbuf+1,x
  sta PPUADDR
  ldy vbuf+2,x
  inx
  inx
  inx
@byte:
  lda vbuf,x
  sta PPUDATA
  inx
  dey
  bne @byte
  jmp @entry
@flushed:
  lda #0
  sta vbuf_len
  lda ppuctrl_s
  sta PPUCTRL
  lda ppumask_s
  sta PPUMASK
  lda #0
  sta PPUSCROLL
  sta PPUSCROLL
  sta nmi_ready
@sound:
  jsr sound_update
  inc frame
  pla
  tay
  pla
  tax
  pla
irq:
  rti

; Hands the finished frame to the NMI and waits for it to be shown.
wait_frame:
  lda #1
  sta nmi_ready
@wait:
  lda nmi_ready
  bne @wait
  rts

ppu_off:
  lda #0
  sta ppumask_s
  jmp wait_frame

ppu_on:
  lda #$1E
  sta ppumask_s
  jmp wait_frame

hide_sprites:
  lda #$FF
  ldx #0
@loop:
  sta oam,x
  inx
  bne @loop
  rts

; Copies the 1 KiB nametable at (ptr) to $2000. Rendering must be off.
load_nt:
  lda #$20
  sta PPUADDR
  lda #$00
  sta PPUADDR
  ldx #4
  ldy #0
@loop:
  lda (ptr),y
  sta PPUDATA
  iny
  bne @loop
  inc ptr+1
  dex
  bne @loop
  rts

read_pad:
  lda pad
  sta pad_prev
  lda #1
  sta JOY1
  lsr a
  sta JOY1
  ldx #8
@loop:
  lda JOY1
  lsr a
  rol pad
  dex
  bne @loop
  lda pad_prev
  eor #$FF
  and pad
  sta pad_new
  rts

; 16-bit Galois LFSR. Returns a random byte in A. Clobbers Y, keeps X.
random:
  ldy #8
  lda seed
@loop:
  asl a
  rol seed+1
  bcc @skip
  eor #$39
@skip:
  dey
  bne @loop
  sta seed
  rts

; Queues a ready-made VRAM update (hi, lo, len, bytes) at A (low), Y (high).
vb_text_ay:
  sta ptr
  sty ptr+1
  ldy #2
  lda (ptr),y
  clc
  adc #3
  sta tmp
  ldx vbuf_len
  ldy #0
@loop:
  lda (ptr),y
  sta vbuf,x
  inx
  iny
  cpy tmp
  bne @loop
  stx vbuf_len
  rts

twinkle_stars:
  lda frame
  and #7
  bne @done
  inc twinkle
  lda twinkle
  and #3
  tax
  ldy vbuf_len
  lda #$3F
  sta vbuf,y
  lda #$02
  sta vbuf+1,y
  lda #1
  sta vbuf+2,y
  lda twinkle_colors,x
  sta vbuf+3,y
  tya
  clc
  adc #4
  sta vbuf_len
@done:
  rts

; ---------------------------------------------------------------- title

enter_title:
  jsr ppu_off
  lda #<title_nam
  sta ptr
  lda #>title_nam
  sta ptr+1
  jsr load_nt
  lda #>TITLE_HI_ADDR
  sta PPUADDR
  lda #<TITLE_HI_ADDR
  sta PPUADDR
  ldx #0
@digit:
  lda hiscore,x
  ora #$30
  sta PPUDATA
  inx
  cpx #6
  bne @digit
  jsr hide_sprites
  ldx #0
@sprite:
  lda title_sprites,x
  sta oam,x
  inx
  cpx #title_sprites_end - title_sprites
  bne @sprite
  lda #ST_TITLE
  sta state
  lda #0
  sta timer
  sta idle
  sta demo
  jsr music_start
  jmp ppu_on

title_update:
  inc timer
  bne @counted
  inc idle              ; about 13 seconds without input starts the demo
  lda idle
  cmp #3
  bcc @counted
  lda #1
  sta demo
  jmp enter_play
@counted:
  jsr twinkle_stars
  lda timer
  and #31
  bne @input
  lda timer
  and #32
  beq @show
  lda #<str_title_blank
  ldy #>str_title_blank
  jsr vb_text_ay
  jmp @input
@show:
  lda #<str_title_press
  ldy #>str_title_press
  jsr vb_text_ay
@input:
  lda pad_new
  and #BTN_START|BTN_A
  beq @done
  lda frame             ; the moment you press START seeds the game
  eor seed
  sta seed
  lda timer
  eor seed+1
  ora #1
  sta seed+1
  lda #0
  sta demo
  lda #<sfx_start
  ldy #>sfx_start
  jsr sfx_play
  jmp enter_play
@done:
  rts

.include "play.s"
.include "sound.s"
.include "data.s"

.org $FFFA
  .word nmi, reset, irq
