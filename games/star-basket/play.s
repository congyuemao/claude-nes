; Star Basket: playing, scoring and game over.

enter_play:
  jsr ppu_off
  lda #<play_nam
  sta ptr
  lda #>play_nam
  sta ptr+1
  jsr load_nt
  lda demo
  beq @not_demo
  lda #>(PAUSE_ADDR+1)
  sta PPUADDR
  lda #<(PAUSE_ADDR+1)
  sta PPUADDR
  ldx #0
@demo_text:
  lda str_demo+3,x
  sta PPUDATA
  inx
  cpx #4
  bne @demo_text
@not_demo:
  jsr hide_sprites
  lda #0
  sta idle
  sta timer
  ldx #5
@score:
  sta score,x
  dex
  bpl @score
  ldx #MAX_OBJ-1
@obj:
  sta obj_type,x
  dex
  bpl @obj
  ldx #MAX_SPK-1
@spark:
  sta spk_t,x
  dex
  bpl @spark
  sta caught
  sta paused
  sta pinv
  sta pdir
  sta pstep
  lda #3
  sta lives
  lda #1
  sta level
  jsr set_speed
  lda #50
  sta spawn_t
  lda #120
  sta px
  lda #ST_PLAY
  sta state
  jsr draw_sprites
  jmp ppu_on

set_speed:
  ldx level
  lda speed_lo-1,x
  sta fall_lo
  lda speed_hi-1,x
  sta fall_hi
  rts

play_update:
  lda demo
  beq @human
  lda pad_new           ; any button ends the demo
  bne @leave_demo
  lda idle              ; and so does time: about 50 seconds
  cmp #12
  bcc @autopilot
@leave_demo:
  jmp enter_title
@autopilot:
  jsr demo_input
  jmp @play
@human:
  lda pad_new
  and #BTN_START
  beq @running
  lda paused
  eor #1
  sta paused
  beq @resume
  lda #<str_pause
  ldy #>str_pause
  jsr vb_text_ay
  jsr music_stop
  lda #<sfx_pause
  ldy #>sfx_pause
  jmp sfx_play
@resume:
  lda #<str_unpause
  ldy #>str_unpause
  jsr vb_text_ay
  jmp music_resume
@running:
  lda paused
  beq @play
  rts
@play:
  inc timer
  bne @tick
  inc idle
@tick:
  jsr move_player
  jsr spawn_objects
  jsr update_objects
  lda score_dirty
  beq @drawn
  lda #0
  sta score_dirty
  jsr hud_score
@drawn:
  jsr update_sparks
  lda pinv
  beq @steady
  dec pinv
@steady:
  jsr twinkle_stars
  jmp draw_sprites

move_player:
  lda #2
  sta tmp
  lda pad
  and #BTN_B
  beq @walk_speed
  inc tmp
@walk_speed:
  lda pad
  and #BTN_LEFT
  beq @right
  lda #$40
  sta pdir
  lda px
  sec
  sbc tmp
  cmp #8
  bcs @set_left
  lda #8
@set_left:
  sta px
  jmp @walking
@right:
  lda pad
  and #BTN_RIGHT
  beq @still
  lda #0
  sta pdir
  lda px
  clc
  adc tmp
  cmp #233
  bcc @set_right
  lda #232
@set_right:
  sta px
@walking:
  inc pstep
  bne @done
  inc pstep
@done:
  rts
@still:
  lda #0
  sta pstep
  rts

spawn_objects:
  dec spawn_t
  bne @done
  jsr random
  and #15
  ldx level
  clc
  adc spawn_gap-1,x
  sta spawn_t
  ldx #MAX_OBJ-1
@find:
  lda obj_type,x
  beq @free
  dex
  bpl @find
@done:
  rts
@free:
  jsr random
  cmp #224
  bcs @free
  adc #12
  sta obj_x,x
  lda #28
  sta obj_y,x
  lda #0
  sta obj_sub,x
  jsr random
  ldy level
  cmp meteor_odds-1,y
  bcs @not_meteor
  lda #OBJ_METEOR
  bne @set
@not_meteor:
  cmp #240
  bcc @not_gold
  lda #OBJ_GOLD
  bne @set
@not_gold:
  cmp #228
  bcc @star
  lda lives
  cmp #3
  bcs @star
  lda #OBJ_HEART
  bne @set
@star:
  lda #OBJ_STAR
@set:
  sta obj_type,x
  tay
  lda type_tile,y
  sta obj_tile,x
  lda type_attr,y
  sta obj_attr,x
  lda type_alt,y
  sta obj_alt,x
  rts

update_objects:
  ldx #MAX_OBJ-1
@loop:
  lda obj_type,x
  bne @live
  jmp @next
@live:
  cmp #OBJ_HEART
  bne @fall
  inc obj_y,x           ; hearts float down at one pixel per frame
  jmp @moved
@fall:
  lda obj_sub,x
  clc
  adc fall_lo
  sta obj_sub,x
  lda obj_y,x
  adc fall_hi
  sta obj_y,x
@moved:
  lda obj_y,x
  cmp #185
  bcc @next
  lda obj_type,x
  cmp #OBJ_METEOR
  beq @meteor
  lda obj_x,x           ; caught when it lands in the basket:
  sec                   ; x within [px-6, px+13], y within [185, 196]
  sbc px
  clc
  adc #6
  cmp #20
  bcs @ground
  lda obj_y,x
  cmp #197
  bcs @ground
  jsr catch_item
  jmp @next
@meteor:
  lda obj_x,x           ; meteors hurt anywhere on the kid (a fair, narrow box)
  sec
  sbc px
  clc
  adc #4
  cmp #16
  bcs @ground
  lda obj_y,x
  cmp #206
  bcs @ground
  jsr hit_meteor
  jmp @next
@ground:
  lda obj_y,x
  cmp #GROUND_Y
  bcc @next
  lda obj_type,x
  cmp #OBJ_METEOR
  bne @vanish
  lda #2
  jsr spark_at_obj
  lda #<sfx_thud
  ldy #>sfx_thud
  jsr noise_play
@vanish:
  lda #0
  sta obj_type,x
@next:
  dex
  bmi @done
  jmp @loop
@done:
  rts

; X = object slot. Keeps X.
catch_item:
  lda obj_type,x
  cmp #OBJ_STAR
  bne @gold
  lda #1
  ldy #4
  jsr add_score
  lda #<sfx_catch
  ldy #>sfx_catch
  jsr sfx_play
  lda #1
  jmp @scored
@gold:
  cmp #OBJ_GOLD
  bne @heart
  lda #5
  ldy #4
  jsr add_score
  lda #<sfx_gold
  ldy #>sfx_gold
  jsr sfx_play
  lda #1
  jmp @scored
@heart:
  lda #2
  ldy #4
  jsr add_score
  lda lives
  cmp #3
  bcs @full
  inc lives
  jsr hud_lives
@full:
  lda #<sfx_heart
  ldy #>sfx_heart
  jsr sfx_play
  lda #3
@scored:
  jsr spark_at_obj
  lda #0
  sta obj_type,x
  inc caught
  lda caught
  cmp #10
  bcc @hud
  lda #0
  sta caught
  lda level
  cmp #9
  bcs @hud
  inc level
  jsr set_speed_keep_x
  jsr hud_level
  lda level             ; level-up bonus: 100 points per level
  ldy #3
  jsr add_score
  lda #<sfx_level
  ldy #>sfx_level
  jsr sfx_play
@hud:
  lda #1
  sta score_dirty
  rts

set_speed_keep_x:
  txa
  pha
  jsr set_speed
  pla
  tax
  rts

; X = object slot. Keeps X.
hit_meteor:
  lda #0
  sta obj_type,x
  lda #2
  jsr spark_at_obj
  lda pinv
  bne @done             ; still blinking: the meteor just shatters
  lda #90
  sta pinv
  dec lives
  jsr hud_lives
  lda #<sfx_hit
  ldy #>sfx_hit
  jsr noise_play
  lda lives
  bne @done
  jmp enter_over
@done:
  rts

; A = digit value 0-9, Y = digit position (5 = ones). Keeps X.
add_score:
  clc
  adc score,y
@carry:
  cmp #10
  bcc @store
  sbc #10
  sta score,y
  dey
  bmi @max
  lda score,y
  adc #0
  jmp @carry
@store:
  sta score,y
  rts
@max:
  ldy #5
  lda #9
@nines:
  sta score,y
  dey
  bpl @nines
  rts

; A = sprite palette. X = object slot. Keeps X.
spark_at_obj:
  sta tmp+2
  ldy #MAX_SPK-1
@find:
  lda spk_t,y
  beq @free
  dey
  bpl @find
  ldy #0
@free:
  lda #16
  sta spk_t,y
  lda obj_x,x
  sta spk_x,y
  lda obj_y,x
  sta spk_y,y
  lda tmp+2
  sta spk_a,y
  rts

update_sparks:
  ldx #MAX_SPK-1
@loop:
  lda spk_t,x
  beq @next
  dec spk_t,x
  lda frame
  and #1
  bne @next
  dec spk_y,x
@next:
  dex
  bpl @loop
  rts

hud_score:
  txa
  pha
  ldx vbuf_len
  lda #>PLAY_SCORE_ADDR
  sta vbuf,x
  lda #<PLAY_SCORE_ADDR
  sta vbuf+1,x
  lda #6
  sta vbuf+2,x
  ldy #0
@digit:
  lda score,y
  ora #$30
  sta vbuf+3,x
  inx
  iny
  cpy #6
  bne @digit
  inx
  inx
  inx
  stx vbuf_len
  pla
  tax
  rts

hud_level:
  txa
  pha
  ldx vbuf_len
  lda #>PLAY_LEVEL_ADDR
  sta vbuf,x
  lda #<PLAY_LEVEL_ADDR
  sta vbuf+1,x
  lda #1
  sta vbuf+2,x
  lda level
  ora #$30
  sta vbuf+3,x
  txa
  clc
  adc #4
  sta vbuf_len
  pla
  tax
  rts

hud_lives:
  txa
  pha
  ldx vbuf_len
  lda #>PLAY_HEARTS_ADDR
  sta vbuf,x
  lda #<PLAY_HEARTS_ADDR
  sta vbuf+1,x
  lda #3
  sta vbuf+2,x
  ldy #0
@heart:
  lda #T_HEART
  cpy lives
  bcc @full
  lda #T_HEART_EMPTY
@full:
  sta vbuf+3,x
  inx
  iny
  cpy #3
  bne @heart
  inx
  inx
  inx
  stx vbuf_len
  pla
  tax
  rts

draw_sprites:
  lda pinv
  and #4
  beq @kid
  lda #$FF
  sta oam+0
  sta oam+4
  sta oam+8
  sta oam+12
  jmp @objects
@kid:
  ldy #0
  lda pstep
  beq @frame
  lsr a
  lsr a
  lsr a
  and #3
  tay
  lda walk_frames,y
  tay
@frame:
  tya
  asl a
  asl a
  tax
  lda #PLAYER_Y-1
  sta oam+0
  sta oam+4
  lda #PLAYER_Y+7
  sta oam+8
  sta oam+12
  lda pdir
  sta oam+2
  sta oam+6
  sta oam+10
  sta oam+14
  bne @flip
  stx oam+1
  inx
  stx oam+5
  inx
  stx oam+9
  inx
  stx oam+13
  jmp @kid_x
@flip:
  stx oam+5
  inx
  stx oam+1
  inx
  stx oam+13
  inx
  stx oam+9
@kid_x:
  lda px
  sta oam+3
  sta oam+11
  clc
  adc #8
  sta oam+7
  sta oam+15
@objects:
  ldx #0
  ldy #16
@obj:
  lda obj_type,x
  bne @obj_live
  lda #$FF
  sta oam,y
  bne @obj_next
@obj_live:
  lda obj_y,x
  sec
  sbc #1
  sta oam,y
  lda frame             ; every 4 frames: twinkle or flicker
  and #4
  bne @alt
  lda obj_tile,x
  jmp @tile
@alt:
  lda obj_alt,x
@tile:
  sta oam+1,y
  cmp #S_GOLD
  bne @plain
  lda frame             ; gold stars flash between two palettes
  and #8
  lsr a
  lsr a
  eor obj_attr,x
  jmp @attr
@plain:
  lda obj_attr,x
@attr:
  sta oam+2,y
  lda obj_x,x
  sta oam+3,y
@obj_next:
  iny
  iny
  iny
  iny
  inx
  cpx #MAX_OBJ
  bne @obj
  ldx #0
@spark:
  lda spk_t,x
  bne @spark_live
  lda #$FF
  sta oam,y
  bne @spark_next
@spark_live:
  lda spk_y,x
  sta oam,y
  lda spk_t,x
  and #4
  beq @spark0
  lda #S_SPARK1
  bne @spark_tile
@spark0:
  lda #S_SPARK0
@spark_tile:
  sta oam+1,y
  lda spk_a,x
  sta oam+2,y
  lda spk_x,x
  sta oam+3,y
@spark_next:
  iny
  iny
  iny
  iny
  inx
  cpx #MAX_SPK
  bne @spark
  rts

; ---------------------------------------------------------------- game over

; Called from inside the object loop: keeps X.
enter_over:
  txa
  pha
  lda #ST_OVER
  sta state
  lda #120
  sta timer
  lda #0
  sta pinv
  sta pstep
  ldx #MAX_OBJ-1
@clear:
  sta obj_type,x
  dex
  bpl @clear
  jsr music_stop
  lda #<sfx_over
  ldy #>sfx_over
  jsr sfx_play
  lda #<attr_over
  ldy #>attr_over
  jsr vb_text_ay
  lda #<str_over
  ldy #>str_over
  jsr vb_text_ay
  lda demo
  bne @done
  jsr check_hiscore
  bcc @done
  lda #<str_newhi
  ldy #>str_newhi
  jsr vb_text_ay
@done:
  pla
  tax
  rts

over_update:
  jsr update_sparks
  jsr twinkle_stars
  jsr draw_sprites
  lda timer
  beq @ready
  dec timer
  bne @done
  lda demo
  beq @prompt
  jmp enter_title
@prompt:
  lda #<attr_press
  ldy #>attr_press
  jsr vb_text_ay
@ready:
  lda frame
  and #31
  bne @input
  lda frame
  and #32
  beq @show
  lda #<str_press_blank
  ldy #>str_press_blank
  jsr vb_text_ay
  jmp @input
@show:
  lda #<str_press
  ldy #>str_press
  jsr vb_text_ay
@input:
  lda pad_new
  and #BTN_START|BTN_A
  beq @done
  jmp enter_title
@done:
  rts

; Carry set (and the save updated) when the score beats the high score.
check_hiscore:
  ldx #0
@cmp:
  lda score,x
  cmp hiscore,x
  bcc @lower
  bne @higher
  inx
  cpx #6
  bne @cmp
@lower:
  clc
  rts
@higher:
  ldx #5
@copy:
  lda score,x
  sta hiscore,x
  dex
  bpl @copy
  jsr save_hiscore
  sec
  rts

load_hiscore:
  ldx #3
@sig:
  lda SRAM,x
  cmp sram_sig,x
  bne @fresh
  dex
  bpl @sig
  ldx #5
@digit:
  lda SRAM+4,x
  cmp #10
  bcs @fresh
  sta hiscore,x
  dex
  bpl @digit
  rts
@fresh:
  lda #0
  ldx #5
@zero:
  sta hiscore,x
  dex
  bpl @zero
  rts

save_hiscore:
  ldx #3
@sig:
  lda sram_sig,x
  sta SRAM,x
  dex
  bpl @sig
  ldx #5
@digit:
  lda hiscore,x
  sta SRAM+4,x
  dex
  bpl @digit
  rts

; The demo autopilot: dodge low meteors, otherwise chase the lowest catch.
demo_input:
  lda #0
  sta pad
  ldx #MAX_OBJ-1
@danger:
  lda obj_type,x
  cmp #OBJ_METEOR
  bne @safe
  lda obj_y,x
  cmp #140
  bcc @safe
  lda obj_x,x
  sec
  sbc px
  clc
  adc #18               ; meteor x - kid x + 18, close when below 36
  cmp #36
  bcs @safe
  cmp #22               ; meteor left of the kid's centre: run right
  bcc @flee_right
  lda #BTN_LEFT|BTN_B
  sta pad
  rts
@flee_right:
  lda #BTN_RIGHT|BTN_B
  sta pad
  rts
@safe:
  dex
  bpl @danger
  lda #0
  sta tmp+1             ; lowest y so far
  lda #$FF
  sta tmp               ; its slot, $FF for none
  ldx #MAX_OBJ-1
@find:
  lda obj_type,x
  beq @skip
  cmp #OBJ_METEOR
  beq @skip
  lda obj_y,x
  cmp tmp+1
  bcc @skip
  sta tmp+1
  stx tmp
@skip:
  dex
  bpl @find
  ldx tmp
  bmi @stay
  lda obj_x,x
  sec
  sbc #4                ; centre the basket under it
  sec
  sbc px
  bcc @left
  cmp #3
  bcc @stay
  cmp #48
  lda #BTN_RIGHT
  bcc @right_walk
  ora #BTN_B
@right_walk:
  sta pad
  rts
@left:
  cmp #$FD
  bcs @stay
  cmp #$D0
  lda #BTN_LEFT
  bcs @left_walk
  ora #BTN_B
@left_walk:
  sta pad
@stay:
  rts
