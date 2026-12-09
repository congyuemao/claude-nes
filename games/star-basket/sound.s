; Star Basket sound: a two-voice song plus sound effects, updated once per NMI.
; Song streams are (note, frames) pairs; note 0 is a rest and $FF loops.
; Pulse 1 effects are (note, $4000 value) per frame; noise effects are
; ($400E period, $400C volume) per frame. Both end with $FF.

music_start:
  lda #<song_lead
  sta mus_p0
  lda #>song_lead
  sta mus_p0+1
  lda #<song_bass
  sta mus_p1
  lda #>song_bass
  sta mus_p1+1
  lda #1
  sta mus_t0
  sta mus_t1
  sta mus_on
  rts

music_resume:
  lda #1
  sta mus_on
  rts

music_stop:
  lda #0
  sta mus_on
  lda #$30
  sta $4004
  lda #$80
  sta $4008
  sta $400B
  rts

; A = effect address low byte, Y = high byte. Keeps X.
sfx_play:
  pha
  lda #0
  sta sfx_on
  pla
  sta sfx_p
  sty sfx_p+1
  lda #$FF
  sta sfx_hi
  lda #1
  sta sfx_on
  rts

; A = effect address low byte, Y = high byte. Keeps X.
noise_play:
  pha
  lda #0
  sta nse_on
  pla
  sta nse_p
  sty nse_p+1
  lda #1
  sta nse_on
  rts

sound_update:
  lda mus_on
  beq @effects
  dec mus_t0
  bne @bass
  jsr lead_next
@bass:
  dec mus_t1
  bne @effects
  jsr bass_next
@effects:
  jsr sfx_update
  jmp noise_update

lead_next:
  ldy #0
  lda (mus_p0),y
  cmp #$FF
  bne @note
  lda #<song_lead
  sta mus_p0
  lda #>song_lead
  sta mus_p0+1
  lda (mus_p0),y
@note:
  tax
  iny
  lda (mus_p0),y
  sta mus_t0
  lda mus_p0
  clc
  adc #2
  sta mus_p0
  bcc @play
  inc mus_p0+1
@play:
  cpx #0
  beq @rest
  lda #$47              ; 25% duty, decaying envelope
  sta $4004
  lda #$08              ; sweep off (negate set so it never mutes)
  sta $4005
  lda pulse_lo,x
  sta $4006
  lda pulse_hi,x
  ora #$08
  sta $4007
  rts
@rest:
  lda #$30
  sta $4004
  rts

bass_next:
  ldy #0
  lda (mus_p1),y
  cmp #$FF
  bne @note
  lda #<song_bass
  sta mus_p1
  lda #>song_bass
  sta mus_p1+1
  lda (mus_p1),y
@note:
  tax
  iny
  lda (mus_p1),y
  sta mus_t1
  lda mus_p1
  clc
  adc #2
  sta mus_p1
  bcc @play
  inc mus_p1+1
@play:
  cpx #0
  beq @rest
  lda #$38              ; linear counter: the note stops by itself after 14 frames
  sta $4008
  lda tri_lo,x
  sta $400A
  lda tri_hi,x
  ora #$08
  sta $400B
@rest:
  rts

sfx_update:
  lda sfx_on
  beq @done
  ldy #0
  lda (sfx_p),y
  cmp #$FF
  beq @end
  tax
  iny
  lda (sfx_p),y
  sta $4000
  lda #$08
  sta $4001
  lda pulse_lo,x
  sta $4002
  lda pulse_hi,x
  cmp sfx_hi
  beq @advance
  sta sfx_hi
  ora #$08
  sta $4003
@advance:
  lda sfx_p
  clc
  adc #2
  sta sfx_p
  bcc @done
  inc sfx_p+1
@done:
  rts
@end:
  lda #0
  sta sfx_on
  lda #$30
  sta $4000
  rts

noise_update:
  lda nse_on
  beq @done
  ldy #0
  lda (nse_p),y
  cmp #$FF
  beq @end
  sta $400E
  iny
  lda (nse_p),y
  sta $400C
  lda #$08
  sta $400F
  lda nse_p
  clc
  adc #2
  sta nse_p
  bcc @done
  inc nse_p+1
@done:
  rts
@end:
  lda #0
  sta nse_on
  lda #$30
  sta $400C
  rts
