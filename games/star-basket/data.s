; Star Basket data: palettes, text, tuning tables, the song and the effects.

palette:
  .byte $01, $30, $21, $0F,  $01, $1A, $2A, $17,  $01, $38, $27, $16,  $01, $30, $10, $00
  .byte $01, $16, $37, $07,  $01, $27, $28, $30,  $01, $10, $16, $27,  $01, $16, $36, $30

twinkle_colors:
  .byte $21, $31, $30, $31

sram_sig:
  .byte "SB26"

title_sprites:
  .byte 111, S_STAR, 1, LEGEND_X0
  .byte 111, S_GOLD, 1, LEGEND_X1
  .byte 111, S_HEART, 3, LEGEND_X2
  .byte 111, S_METEOR, 2, LEGEND_X3
  .byte PLAYER_Y-1, 0, 0, 120
  .byte PLAYER_Y-1, 1, 0, 128
  .byte PLAYER_Y+7, 2, 0, 120
  .byte PLAYER_Y+7, 3, 0, 128
title_sprites_end:

; Per level (1-9): fall speed in 1/256 pixels, frames between drops,
; and the chance out of 256 that a drop is a meteor.
speed_lo:    .byte $20, $48, $70, $A0, $D0, $00, $30, $60, $90
speed_hi:    .byte 1, 1, 1, 1, 1, 2, 2, 2, 2
spawn_gap:   .byte 46, 42, 38, 34, 30, 27, 24, 21, 18
meteor_odds: .byte 56, 66, 76, 86, 96, 104, 110, 116, 120

; Indexed by object type: none, star, gold star, heart, meteor.
type_tile: .byte 0, S_STAR, S_GOLD, S_HEART, S_METEOR
type_attr: .byte 0, 1, 1, 3, 2
type_alt:  .byte 0, S_STAR^$08, S_GOLD, S_HEART, S_METEOR^$04  ; twinkle / flame frame

walk_frames: .byte 1, 0, 2, 0

str_title_press: .byte >TITLE_PRESS_ADDR, <TITLE_PRESS_ADDR, 11, "PRESS START"
str_title_blank: .byte >TITLE_PRESS_ADDR, <TITLE_PRESS_ADDR, 11, "           "
str_demo:        .byte >(PAUSE_ADDR+1), <(PAUSE_ADDR+1), 4, "DEMO"
str_pause:       .byte >PAUSE_ADDR, <PAUSE_ADDR, 5, "PAUSE"
str_unpause:     .byte >PAUSE_ADDR, <PAUSE_ADDR, 5, "     "
str_over:        .byte >OVER_ADDR, <OVER_ADDR, 9, "GAME OVER"
str_newhi:       .byte >NEWHI_ADDR, <NEWHI_ADDR, 13, "NEW HI-SCORE!"
str_press:       .byte >PRESS_ADDR, <PRESS_ADDR, 11, "PRESS START"
str_press_blank: .byte >PRESS_ADDR, <PRESS_ADDR, 11, "           "
attr_over:       .byte >(OVER_ATTR_ADDR+2), <(OVER_ATTR_ADDR+2), 3, $0A, $0A, $0A
attr_press:      .byte >(PRESS_ATTR_ADDR+2), <(PRESS_ATTR_ADDR+2), 4, $0A, $0A, $0A, $0A

; The song, composed for this game: 16 bars at 180 beats per minute.
E8 = 10                 ; eighth note
Q4 = 20                 ; quarter note
H2 = 40                 ; half note
song_lead:
  .byte N_G4, E8, N_C5, E8, N_E5, E8, N_G5, E8, N_E5, Q4, N_C5, Q4
  .byte N_A4, E8, N_C5, E8, N_E5, E8, N_A5, E8, N_G5, Q4, N_E5, Q4
  .byte N_F5, E8, N_E5, E8, N_D5, E8, N_C5, E8, N_A4, Q4, N_C5, Q4
  .byte N_D5, E8, N_E5, E8, N_D5, E8, N_B4, E8, N_G4, H2
  .byte N_G4, E8, N_C5, E8, N_E5, E8, N_G5, E8, N_C6, Q4, N_G5, Q4
  .byte N_A5, E8, N_G5, E8, N_E5, E8, N_C5, E8, N_D5, Q4, N_E5, Q4
  .byte N_F5, Q4, N_E5, E8, N_D5, E8, N_G5, Q4, N_B4, Q4
  .byte N_C5, H2, 0, H2
  .byte N_A5, Q4, N_G5, E8, N_F5, E8, N_A5, Q4, N_C6, Q4
  .byte N_G5, Q4, N_E5, E8, N_C5, E8, N_G5, H2
  .byte N_F5, Q4, N_E5, E8, N_D5, E8, N_F5, Q4, N_A5, Q4
  .byte N_G5, E8, N_F5, E8, N_E5, E8, N_D5, E8, N_B4, H2
  .byte N_A5, Q4, N_G5, E8, N_F5, E8, N_A5, Q4, N_C6, Q4
  .byte N_B5, Q4, N_G5, E8, N_E5, E8, N_A5, H2
  .byte N_F5, E8, N_G5, E8, N_A5, E8, N_F5, E8, N_G5, Q4, N_D5, Q4
  .byte N_C5, E8, N_G4, E8, N_C5, Q4, 0, H2
  .byte $FF
song_bass:
  .byte N_C3, Q4, N_G3, Q4, N_C4, Q4, N_G3, Q4
  .byte N_A2, Q4, N_E3, Q4, N_A3, Q4, N_E3, Q4
  .byte N_F2, Q4, N_C3, Q4, N_F3, Q4, N_C3, Q4
  .byte N_G2, Q4, N_D3, Q4, N_G3, Q4, N_D3, Q4
  .byte N_C3, Q4, N_G3, Q4, N_C4, Q4, N_G3, Q4
  .byte N_A2, Q4, N_E3, Q4, N_A3, Q4, N_E3, Q4
  .byte N_F2, Q4, N_C3, Q4, N_G2, Q4, N_D3, Q4
  .byte N_C3, Q4, N_G3, Q4, N_C3, Q4, 0, Q4
  .byte N_F2, Q4, N_C3, Q4, N_F3, Q4, N_C3, Q4
  .byte N_C3, Q4, N_G3, Q4, N_C4, Q4, N_G3, Q4
  .byte N_D3, Q4, N_A3, Q4, N_D4, Q4, N_A3, Q4
  .byte N_G2, Q4, N_D3, Q4, N_G3, Q4, N_D3, Q4
  .byte N_F2, Q4, N_C3, Q4, N_F3, Q4, N_C3, Q4
  .byte N_E3, Q4, N_B3, Q4, N_A2, Q4, N_E3, Q4
  .byte N_F2, Q4, N_C3, Q4, N_G2, Q4, N_D3, Q4
  .byte N_C3, Q4, N_G3, Q4, N_C3, Q4, 0, Q4
  .byte $FF

sfx_catch:
  .byte N_E5, $BA, N_A5, $B9, N_E6, $B8, N_A6, $B6, N_A6, $B3, $FF
sfx_gold:
  .byte N_C5, $BC, N_C5, $BC, N_E5, $BB, N_E5, $BB, N_G5, $BA, N_G5, $BA
  .byte N_C6, $B9, N_C6, $B9, N_E6, $B8, N_E6, $B7, N_G6, $B6, N_G6, $B4, N_G6, $B2, $FF
sfx_heart:
  .byte N_A5, $7A, N_A5, $7A, N_A5, $79, N_E6, $79, N_E6, $78, N_E6, $76, N_E6, $74, N_E6, $72, $FF
sfx_level:
  .byte N_G5, $BB, N_G5, $BB, N_G5, $BA, N_G5, $BA
  .byte N_C6, $BB, N_C6, $BB, N_C6, $BA, N_C6, $BA
  .byte N_E6, $BB, N_E6, $BB, N_E6, $BA, N_E6, $BA
  .byte N_G6, $BB, N_G6, $BB, N_G6, $BA, N_G6, $B9, N_G6, $B8, N_G6, $B6, N_G6, $B4, N_G6, $B2, $FF
sfx_start:
  .byte N_C5, $BA, N_C5, $BA, N_E5, $BA, N_E5, $BA, N_G5, $BA, N_G5, $BA
  .byte N_C6, $BA, N_C6, $B8, N_C6, $B6, N_C6, $B3, $FF
sfx_pause:
  .byte N_E6, $78, N_E6, $78, N_E6, $76, 0, $30, 0, $30, N_E6, $78, N_E6, $76, N_E6, $73, $FF
sfx_over:
  .byte N_G5, $7A, N_G5, $7A, N_G5, $7A, N_G5, $79, N_G5, $78, N_G5, $76, N_G5, $74, N_G5, $72
  .byte N_E5, $7A, N_E5, $7A, N_E5, $7A, N_E5, $79, N_E5, $78, N_E5, $76, N_E5, $74, N_E5, $72
  .byte N_C5, $7A, N_C5, $7A, N_C5, $7A, N_C5, $79, N_C5, $78, N_C5, $76, N_C5, $74, N_C5, $72
  .byte N_G4, $7A, N_G4, $7A, N_G4, $7A, N_G4, $7A, N_G4, $79, N_G4, $79, N_G4, $78, N_G4, $78
  .byte N_G4, $77, N_G4, $76, N_G4, $75, N_G4, $74, N_G4, $73, N_G4, $72, N_G4, $71, $FF
sfx_hit:
  .byte $06, $3F, $07, $3E, $08, $3D, $0A, $3C, $0B, $3B, $0C, $3A, $0D, $38
  .byte $0E, $36, $0E, $34, $0F, $33, $0F, $32, $0F, $31, $FF
sfx_thud:
  .byte $0C, $36, $0D, $35, $0E, $33, $0F, $32, $0F, $31, $FF

.include "build/tables.inc"

title_nam: .incbin "build/title.nam"
play_nam:  .incbin "build/play.nam"
