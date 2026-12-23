use super::*;

// With no competing writes or OAM DMA, the CPU halts on the clock after
// the request. A dummy and optional alignment cycle precede the read on a get.
fn fetch(apu: &mut Apu, value: u8) -> (u64, u16) {
    for _ in 0..4000 {
        apu.clock();
        if apu.dmc_dma_pending() {
            let request = apu.next_cycle - 1;
            let address = apu.dmc_dma_address();
            assert!(!apu.dmc_dma_pending());
            advance(apu, if request.is_multiple_of(2) { 4 } else { 3 });
            assert!(!apu.dmc_dma_pending());
            assert_eq!(apu.dmc_dma_address(), address);
            apu.dmc_dma_complete(value);
            return (request, address);
        }
    }
    panic!("timed out waiting for DMC DMA");
}

#[test]
fn load_request_delay_depends_on_write_parity_and_status_changes_at_completion() {
    for (write_at, delay) in [(0, 3), (1, 2)] {
        let mut apu = Apu::new(Region::Ntsc);
        apu.write(0x4010, 0x80);
        apu.write(0x4012, 0xf1);
        advance(&mut apu, write_at + 1);
        apu.write(0x4015, 0x10);
        assert!(!apu.dmc_dma_pending());
        for _ in 1..delay {
            apu.clock();
            assert!(!apu.dmc_dma_pending());
        }
        apu.clock();
        assert!(apu.dmc_dma_pending());
        assert_eq!(apu.dmc_dma_address(), 0xfc40);
        for _ in 0..4 {
            // Hold the transfer open to check status and IRQ before completion.
            apu.clock();
            assert!(!apu.dmc_dma_pending());
            assert_eq!(apu.read_status(), 0x10);
            assert!(!apu.irq());
        }
        apu.dmc_dma_complete(0x23);
        assert!(apu.irq());
        assert_eq!(apu.read_status(), 0x80);
        assert_eq!(apu.read_status(), 0x80);
        apu.write(0x4010, 0x0f);
        assert_eq!(apu.peek_status(), 0);
    }
}

#[test]
fn snapshot_preserves_an_in_flight_fetch_and_pending_frame_counter_write() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4010, 0x8f);
    apu.write(0x4012, 0xf1);
    write_cycle(&mut apu, 0x4015, 0x10);
    advance(&mut apu, 3);
    assert!(apu.dmc_dma_pending());
    apu.write(0x4017, 0x80);
    let saved = bincode::serialize(&apu).unwrap();
    let mut restored: Apu = bincode::deserialize(&saved).unwrap();
    assert_eq!(restored.dmc_dma_address(), 0xfc40);
    for chip in [&mut apu, &mut restored] {
        advance(chip, 2);
        chip.dmc_dma_complete(0x55);
        assert!(chip.irq());
    }
    for _ in 0..1000 {
        apu.clock();
        restored.clock();
        assert_eq!(restored.output().to_bits(), apu.output().to_bits());
    }
    assert_eq!(
        bincode::serialize(&restored).unwrap(),
        bincode::serialize(&apu).unwrap()
    );
}

#[test]
fn rates_set_reload_cadence_in_cpu_cycles() {
    let ntsc = [
        428, 380, 340, 320, 286, 254, 226, 214, 190, 160, 142, 128, 106, 84, 72, 54,
    ];
    let pal = [
        398, 354, 316, 298, 276, 236, 210, 198, 176, 148, 132, 118, 98, 78, 66, 50,
    ];
    for (region, periods) in [
        (Region::Ntsc, ntsc),
        (Region::Pal, pal),
        (Region::Dendy, ntsc),
    ] {
        for (rate, period) in periods.into_iter().enumerate() {
            let mut apu = Apu::new(region);
            apu.write(0x4010, rate as u8 | 0x80);
            apu.write(0x4013, 1); // 17 bytes, IRQ at fetch 17.
            write_cycle(&mut apu, 0x4015, 16);
            fetch(&mut apu, 0);
            let (mut prev, _) = fetch(&mut apu, 0);
            // Timer edges start on cycle zero. The eighth loads the shifter
            // and requests the next byte on that same clock.
            assert_eq!(prev, 7 * period, "{region:?} rate {rate}");
            for index in 2..17 {
                let (request, addr) = fetch(&mut apu, 0);
                assert_eq!(request - prev, 8 * period, "{region:?} rate {rate}");
                assert_eq!(addr, 0xc000 + index);
                prev = request;
            }
            assert_eq!(apu.peek_status() & 0x90, 0x80);
        }
    }
}

#[test]
fn address_wrap_and_loop_restart_use_latest_programmed_address_and_length() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4010, 0xcf);
    apu.write(0x4012, 0xff); // 65 bytes: $ffc0 through $ffff, then $8000.
    apu.write(0x4013, 4);
    write_cycle(&mut apu, 0x4015, 16);
    apu.write(0x4012, 3);
    apu.write(0x4013, 0);
    for i in 0..65 {
        let (_, addr) = fetch(&mut apu, 0x55);
        assert_eq!(addr, if i == 64 { 0x8000 } else { 0xffc0 + i });
        assert_eq!(apu.peek_status() & 0x90, 16);
    }
    apu.write(0x4010, 0x8f);
    assert_eq!(fetch(&mut apu, 0x55).1, 0xc0c0);
    assert_eq!(apu.read_status() & 0x90, 0x80);
    apu.write(0x4015, 0);
    assert_eq!(apu.peek_status() & 0x90, 0);
}

#[test]
fn stop_and_restart_retain_sample_buffer_and_shift_lsb_first() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4010, 0x0f);
    apu.write(0x4011, 63);
    write_cycle(&mut apu, 0x4015, 16);
    fetch(&mut apu, 0b0000_0011);
    apu.write(0x4015, 0);
    apu.write(0x4012, 2);
    write_cycle(&mut apu, 0x4015, 16);
    for _ in 0..16 {
        apu.clock();
        assert!(!apu.dmc_dma_pending());
        assert_eq!(apu.peek_status(), 16);
    }
    let (_, addr) = fetch(&mut apu, 0xff);
    assert_eq!(addr, 0xc080);
    assert_eq!(apu.peek_status(), 0);
    // The shifter load requested the fetch, which completed four clocks later.
    advance(&mut apu, 54 - 4 - 1);
    assert_eq!(apu.dmc.level, 63);
    apu.clock(); // First output bit.
    for (i, level) in [65, 67, 65, 63, 61, 59, 57, 55].into_iter().enumerate() {
        if i != 0 {
            advance(&mut apu, 54);
        }
        assert_eq!(apu.dmc.level, level);
    }
    apu.write(0x4015, 0);
    advance(&mut apu, 54);
    assert_eq!(apu.dmc.level, 57); // Second buffered byte still plays.
}

#[test]
fn stopped_inflight_dma_cannot_satisfy_a_new_request() {
    let mut apu = Apu::new(Region::Ntsc);
    write_cycle(&mut apu, 0x4015, 16);
    advance(&mut apu, 4);
    assert!(apu.dmc_dma_pending());
    apu.write(0x4015, 0);
    apu.write(0x4012, 1);
    write_cycle(&mut apu, 0x4015, 16);
    advance(&mut apu, 3);
    assert_eq!(apu.dmc_dma_address(), 0xc000);
    assert!(!apu.dmc_dma_pending());
    apu.dmc_dma_complete(0xaa);
    assert_eq!(apu.peek_status(), 16);
    assert!(apu.dmc_dma_pending());
    assert_eq!(apu.dmc_dma_address(), 0xc040);
    apu.dmc_dma_complete(0xbb);
    assert_eq!(apu.peek_status(), 0);
}

#[test]
fn dac_saturation_preserves_bit_zero() {
    for (start, byte, expected) in [(123, 0xff, 127), (124, 0xff, 126), (3, 0, 1), (4, 0, 0)] {
        let mut apu = Apu::new(Region::Ntsc);
        apu.write(0x4010, 0x0f);
        apu.write(0x4011, start);
        apu.write(0x4015, 16);
        fetch(&mut apu, byte);
        advance(&mut apu, 16 * 54);
        assert_eq!(apu.dmc.level, expected);
    }
}

#[test]
fn soft_reset_acknowledges_irqs_and_preserves_dmc_programming() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4010, 0x8f);
    apu.write(0x4011, 65);
    apu.write(0x4012, 5);
    apu.write(0x4015, 16);
    fetch(&mut apu, 0xff);
    advance(&mut apu, 30000);
    assert_eq!(apu.read_status(), 0xc0);
    apu.reset(true);
    assert_eq!(apu.peek_status(), 0);
    assert_eq!(apu.dmc.level, 1);
    apu.write(0x4015, 16);
    assert_eq!(fetch(&mut apu, 0x67).1, 0xc140);
    assert_eq!(apu.peek_status(), 0x80);
}

#[test]
fn status_bits_and_independent_irq_acknowledgements() {
    let mut apu = Apu::new(Region::Ntsc);
    apu.write(0x4015, 0x1f);
    for addr in [0x4003, 0x4007, 0x400b, 0x400f] {
        apu.write(addr, 8);
    }
    apu.write(0x4010, 0x80);
    assert_eq!(apu.peek_status(), 0x10);
    apu.clock();
    assert_eq!(apu.read_status(), 0x1f);
    fetch(&mut apu, 0);
    advance(&mut apu, 30000);
    assert_eq!(apu.peek_status(), 0xcf);
    assert_eq!(apu.read_status(), 0xcf);
    assert!(apu.irq());
    // A status read arms the frame flag clear for the next get cycle.
    assert_eq!(apu.peek_status(), 0xcf);
    let clocks_to_get = 1 + (apu.next_cycle & 1) as usize;
    advance(&mut apu, clocks_to_get);
    assert_eq!(apu.peek_status(), 0x8f);
    apu.write(0x4015, 5);
    assert_eq!(apu.read_status(), 5);
    assert!(!apu.irq());
}

#[test]
fn power_and_reset_timing_preserve_mode_and_triangle_phase() {
    let mut apu = Apu::new(Region::Ntsc);
    for _ in 0..2 {
        assert_eq!(apu.peek_status(), 0);
        advance(&mut apu, 7); // CPU reset sequence before the first opcode.
        advance(&mut apu, 29828 - 7);
        assert!(!apu.irq());
        apu.clock();
        assert!(apu.irq());
        apu.reset(false);
    }

    apu.write(0x4015, 4);
    apu.write(0x4008, 0xff);
    apu.write(0x400b, 0);
    apu.write(0x4017, 0x80);
    advance(&mut apu, 13);
    let held = apu.output();
    assert!(held > 0.0);
    apu.reset(true);
    assert_eq!(apu.read_status(), 0);
    advance(&mut apu, 90000);
    assert!(!apu.irq()); // Last frame setting was five-step.
    assert_eq!(apu.output(), held);
    apu.set_region(Region::Pal);
    apu.reset(false);
    advance(&mut apu, 33252);
    assert!(!apu.irq());
    apu.clock();
    assert!(apu.irq());
    // Power-on output: only the idle triangle DAC (15) contributes.
    let x = 15.0f32 / 8227.0;
    assert!((apu.output() - 159.79 * x / (1.0 + 100.0 * x)).abs() < 1e-6);
}
