use super::*;

fn clocks(m: &mut dyn Mapper, n: usize) { for _ in 0..n { m.cpu_clock(); } }

#[test]
fn vrc_wiring_nibbles_and_irq_modes() {
    for (id, sub, a, b) in [(21,1,2,4),(21,2,64,128),(23,1,1,2),(23,2,4,8),
                              (25,1,2,1),(25,2,8,4),(21,0,64,128),(23,0,1,2),(25,0,8,4)] {
        let mut m = board(id, sub, 8, 16);
        m.cpu_write(0xb000 | b, 5);
        m.cpu_write(0xb000 | b | a, 3);
        assert_eq!(m.ppu_read(0x400), 0x35);
        m.cpu_write(0x8000, 5);
        m.cpu_write(0x9000 | b, 2);
        assert_eq!(prg(&mut *m), [14,1,5,15]);
        m.cpu_write(0xf000, 14);
        m.cpu_write(0xf000 | a, 15);
        for (mode, cycles) in [(6,2),(2,228)] {
            m.cpu_write(0xf000 | b, mode);
            clocks(&mut *m, cycles-1);
            assert!(!m.irq());
            m.cpu_clock();
            assert!(m.irq());
            m.cpu_write(0xf000 | a | b, 0);
            assert!(!m.irq());
        }
    }
}

#[test]
fn vrc2_microwire_chr_shift_and_hardwired_prg_mode() {
    for (id, sub, high) in [(22,0,2),(23,3,1),(25,3,2)] {
        let mut m = board(id, sub, 8, 8);
        m.cpu_write(0x6004, 1);
        assert_eq!(m.cpu_read(0x6fff, 0xfe), 0xff);
        assert_eq!(m.cpu_read(0x7000, 0xae), 0xae);
        m.cpu_write(0xb000, 2);
        m.cpu_write(0xb000 | high, 1);
        assert_eq!(m.ppu_read(0), if id == 22 { 9 } else { 18 });
        m.cpu_write(0x9003, 3);
        assert_eq!(m.base().mirroring, Mirroring::Horizontal);
        assert_eq!(m.cpu_peek(0xc000), 14);
    }
}

#[test]
fn vrc6_pin_swap_nametables_and_three_dacs() {
    for (id, one, two) in [(24,1,2),(26,2,1)] {
        let mut m = board(id, 0, 8, 8);
        m.cpu_write(0x8000, 3);
        m.cpu_write(0xc000, 11);
        assert_eq!(prg(&mut *m),[6,7,11,15]);
        m.cpu_write(0xd000 | one, 19);
        assert_eq!(m.ppu_peek(0x400), 19);
        m.cpu_write(0xe000 | two, 20);
        m.cpu_write(0xb003, 0x30);
        assert_eq!(m.ppu_read(0x2400), 21);
        for base in [0x9000,0xa000,0xb000] {
            m.cpu_write(base, 0x9f);
            m.cpu_write(base | two, 128);
            clocks(&mut *m, 4);
            assert!(m.audio_output() > 0.0);
            m.cpu_write(base | two, 0);
            assert_eq!(m.audio_output(), 0.0);
        }
        m.cpu_write(0xf000,255);
        m.cpu_write(0xf000 | one,6);
        m.cpu_clock();
        assert!(m.irq());
        m.cpu_write(0xf000 | two,0);
        assert!(!m.irq());
    }
}

#[test]
fn fme_banks_ram_rom_irq_and_psg() {
    let mut i = info(69,0,8,4);
    i.prg_ram_size = 0x4000;
    let mut m = create(&i).unwrap();
    for (reg, val) in [(3,12),(9,5),(8,3)] { m.cpu_write(0x8000,reg); m.cpu_write(0xa000,val); }
    assert_eq!((m.ppu_peek(0xc00), m.cpu_peek(0x8000), m.cpu_peek(0x6000)), (12,5,3));
    for (bank,val) in [(0xc0,45),(0xc1,64)] { m.cpu_write(0xa000,bank); m.cpu_write(0x6000,val); }
    m.cpu_write(0xa000,0xc0);
    assert_eq!(m.cpu_peek(0x6000),45);
    m.cpu_write(0xa000,0x40);
    assert_eq!(m.cpu_read(0x6000,0xea),0xea);
    for (reg,val) in [(14,1),(15,0),(13,129)] { m.cpu_write(0x8000,reg); m.cpu_write(0xa000,val); }
    m.cpu_clock(); assert!(!m.irq());
    m.cpu_clock(); assert!(m.irq());
    for i in 0..3 {
        for (reg,val) in [(7,0x38),(8+i,15)] { m.cpu_write(0xc000,reg); m.cpu_write(0xe000,val); }
        let samples: Vec<_> = (0..32).map(|_| { m.cpu_clock(); m.audio_output() }).collect();
        assert!(samples.contains(&0.0) && samples.iter().any(|&s| s > 0.2));
        m.cpu_write(0xe000,0);
        assert_eq!(m.audio_output(),0.0);
    }
}

#[test]
fn namco163_internal_ports_ciram_irq_and_wave_phase() {
    let mut m = board(19,3,8,4);
    m.cpu_write(0xe000,9);
    assert_eq!(m.cpu_peek(0x8000),9);
    m.cpu_write(0xc000,20);
    assert_eq!(m.ppu_peek(0x2000),20);
    m.cpu_write(0x8000,0xe1); m.cpu_write(0xc800,0xe1);
    m.ppu_write(0x10,0x42);
    assert_eq!(m.ppu_peek(0x2410),0x42);
    m.cpu_write(0x5000,0xfd); m.cpu_write(0x5800,0xff);
    m.cpu_clock(); assert!(!m.irq());
    m.cpu_clock(); assert!(m.irq());
    assert_eq!(m.cpu_read(0x5000,0),255); assert!(m.irq());
    m.cpu_write(0x5000,0); assert!(!m.irq());
    m.cpu_write(0xf800,0x80); m.cpu_write(0x4800,0xff);
    m.cpu_write(0xf800,0xf8);
    for v in [1,0,0,0,0,0,0,15] { m.cpu_write(0x4800,v); }
    assert_eq!(m.cpu_read(0x4800,0),15);
    clocks(&mut *m,15);
    assert!(m.audio_output() > 0.0);
    m.cpu_write(0xf800,0x79); assert_eq!(m.cpu_peek(0x4800),1);
    m.cpu_write(0xe000,64); assert_eq!(m.audio_output(),0.0);
}

#[test]
fn namco210_175_and_340_board_wiring() {
    for sub in [1,2] {
        let mut i = info(210,sub,8,4); i.prg_ram_size = 2048;
        let mut m = create(&i).unwrap();
        m.cpu_write(0xe000,0x45); m.cpu_write(0x8000,9);
        assert_eq!((m.cpu_peek(0x8000),m.ppu_peek(0)),(5,9));
        m.cpu_write(0xc000,1); m.cpu_write(0x6000,99);
        assert_eq!(m.cpu_read(0x6800,0),if sub == 1 {99} else {0});
        assert_eq!(m.base().mirroring,if sub == 1 {Mirroring::Horizontal} else {Mirroring::Vertical});
    }
}
#[test]
fn mmc5_rom_ram_modes_and_multiplier() {
    let mut i = info(5,0,16,8); i.prg_ram_size=65536;
    let mut m=create(&i).unwrap();
    for (addr,v) in [(0x5114,0x85),(0x5115,0x87),(0x5116,0x8d),(0x5117,0x9b)] {m.cpu_write(addr,v);}
    for (mode,want) in [(0,[24,25,26,27]),(1,[6,7,26,27]),(2,[6,7,13,27]),(3,[5,7,13,27])] {
        m.cpu_write(0x5100,mode); assert_eq!(prg(&mut *m),want);
    }
    m.cpu_write(0x5114,3);m.cpu_write(0x5113,3);
    m.cpu_write(0x8001,99);assert_eq!(m.cpu_peek(0x6001),0);
    m.cpu_write(0x5102,2);m.cpu_write(0x5103,1);m.cpu_write(0x8001,99);
    assert_eq!(m.cpu_peek(0x6001),99);
    m.cpu_write(0x5205,253);m.cpu_write(0x5206,17);
    assert_eq!(u16::from_le_bytes([m.cpu_peek(0x5205),m.cpu_peek(0x5206)]),253*17);
}

#[test]
fn mmc5_ppu_fetch_sequence_irq_and_exram() {
    let mut m=board(5,0,8,16);
    m.cpu_write(0x5105,0xff);m.cpu_write(0x5106,0x98);m.cpu_write(0x5107,2);
    assert_eq!((m.ppu_read(0x2001),m.ppu_read(0x23c0)),(0x98,0xaa));
    m.cpu_write(0x5104,2);m.cpu_write(0x5c00,0xc6);m.cpu_write(0x5104,3);m.cpu_write(0x5c00,0);
    assert_eq!(m.cpu_peek(0x5c00),0xc6);
    m.cpu_write(0x5105,0xaa);assert_eq!(m.ppu_peek(0x2000),0);
    m.cpu_write(0x5104,0);assert_eq!(m.ppu_peek(0x2000),0xc6);
    m.cpu_write(0x5104,1);m.snoop_cpu_write(0x2000,32);m.snoop_cpu_write(0x2001,24);
    m.cpu_write(0x5120,13);m.cpu_write(0x5128,9);m.cpu_write(0x5203,1);
    for _ in 0..3 {m.ppu_bus_address(0x2000);}
    assert_eq!(m.cpu_peek(0x5204),64);
    m.ppu_bus_address(0x23c0);assert_eq!(m.ppu_read(0x23c0),255);
    m.ppu_bus_address(0);assert_eq!(m.ppu_read(0),24);
    m.cpu_write(0x5104,0);assert_eq!(m.ppu_read(0),9);
    for _ in 3..=130 {m.ppu_bus_address(0);}
    assert_eq!(m.ppu_read(0),13);
    for _ in 0..3 {m.ppu_bus_address(0x2000);}
    assert_eq!(m.cpu_peek(0x5204),192);assert!(!m.irq());
    m.cpu_write(0x5204,128);assert!(m.irq());m.cpu_read(0x5204,0);assert!(!m.irq());
    clocks(&mut *m,3);assert_eq!(m.cpu_peek(0x5204),0);
}

#[test]
fn mmc5_pulse_and_pcm_read_irq() {
    let mut m=board(5,0,4,1);
    for ch in 0..2 {
        m.cpu_write(0x5015,1<<ch);m.cpu_write(0x5000+4*ch,0x9f);m.cpu_write(0x5003+4*ch,8);
        assert!((0..16).any(|_|{m.cpu_clock();m.audio_output()!=0.}));
        m.cpu_write(0x5015,0);assert_eq!(m.audio_output(),0.);
    }
    m.cpu_write(0x5011,40);let dc=m.audio_output();assert_ne!(dc,0.);
    m.cpu_write(0x5114,128);m.cpu_write(0x5010,129);m.cpu_peek(0x8000);assert!(!m.irq());
    m.cpu_read(0x8000,0);assert!(m.irq());assert_eq!(m.audio_output(),dc);
    assert_ne!(m.cpu_read(0x5010,0)&128,0);assert!(!m.irq());
}

#[test]
fn vrc7_submappers_irq_and_opll_key_on() {
    for (sub,port) in [(1,8),(2,16),(0,16)] {
        let mut m=board(85,sub,8,4);m.cpu_write(0x8000|port,7);m.cpu_write(0xa000|port,19);
        assert_eq!((m.cpu_peek(0xa000),m.ppu_peek(0x400)),(7,19));
        m.cpu_write(0xe000|port,255);m.cpu_write(0xf000,6);m.cpu_clock();assert!(m.irq());
        m.cpu_write(0xf000|port,0);assert!(!m.irq());
        for (reg,val) in [(0x30,0x30),(0x10,0xa1),(0x20,0x17)] {
            m.cpu_write(0x9000|port,reg);m.cpu_write(0x9020|port,val);
        }
        let active=(0..8000).any(|_| {m.cpu_clock();m.audio_output().abs()>0.0001});
        assert_eq!(active,sub!=1);
        m.cpu_write(0xe000,64);assert_eq!(m.audio_output(),0.);
    }
}

fn bus(m:&mut dyn Mapper,scl:bool,sda:bool){m.cpu_write(0x800d,(u8::from(scl)<<5)|(u8::from(sda)<<6));}
fn start(m:&mut dyn Mapper){bus(m,false,true);bus(m,true,true);bus(m,true,false);bus(m,false,false);}
fn stop(m:&mut dyn Mapper){bus(m,false,false);bus(m,true,false);bus(m,true,true);}
fn send_byte(m:&mut dyn Mapper,byte:u8) {
    for bit in (0..8).rev(){let b=byte&(1<<bit)!=0;bus(m,false,b);bus(m,true,b);bus(m,false,b);}
    bus(m,false,true);bus(m,true,true);assert_eq!(m.cpu_read(0x6000,0xff)&16,0);bus(m,false,true);
}
fn receive_byte(m:&mut dyn Mapper)->u8 {
    let mut byte=0;
    for _ in 0..8 {bus(m,true,true);byte=(byte<<1)|((m.cpu_read(0x6000,0)>>4)&1);bus(m,false,true);}
    bus(m,true,true);bus(m,false,true);byte
}
#[test]
fn bandai_serial_save_round_trip() {
    for (id,sub,small) in [(16,5,false),(159,0,true),(157,0,false)] {
        let mut i=info(id,sub,8,4);i.battery=true;i.prg_nvram_size=if small {128} else {256};
        let mut m=create(&i).unwrap();let m=&mut *m;
        start(m);if !small {send_byte(m,0xa0);}
        send_byte(m,if small {0x36*2} else {0x36});send_byte(m,0xb5);send_byte(m,0x49);stop(m);
        let save=m.battery_ram().unwrap().to_vec();assert_eq!(&save[0x36..0x38],&[0xb5,0x49]);
        let mut restored=create(&i).unwrap();restored.load_battery_ram(&save);let m=&mut *restored;
        start(m);if !small {send_byte(m,0xa0);send_byte(m,0x36);start(m);}
        send_byte(m,if small {0x6d} else {0xa1});assert_eq!(receive_byte(m),0xb5);stop(m);
        m.cpu_write(0x8008,3);assert_eq!(m.cpu_peek(0x8000),6);
    }
}
#[test]
fn bandai_irq_register_decode_and_outer_prg_ram() {
    for (sub,reg) in [(4,0x6000),(5,0x8000)] {
        let mut m=board(16,sub,8,4);
        m.cpu_write(reg+2,4);assert_eq!(m.ppu_peek(0x800),4);
        m.cpu_write(reg+8,3);m.cpu_write((reg ^ 0xe000)+8,0);
        assert_eq!(m.cpu_peek(0x8000),6);
        m.cpu_write(reg+11,1);m.cpu_write(reg+10,1);
        m.cpu_clock();assert!(!m.irq());m.cpu_clock();assert!(m.irq());
        m.cpu_write(reg+10,0);assert!(!m.irq());
    }
    let mut m=board(153,0,32,0);m.cpu_write(0x8001,1);m.ppu_bus_address(0x400);
    assert_eq!(prg(&mut *m),[32,33,62,63]);
    m.cpu_write(0x800d,32);m.cpu_write(0x6000,45);assert_eq!(m.cpu_peek(0x6000),45);
}
