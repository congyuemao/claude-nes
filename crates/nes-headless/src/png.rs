//! Minimal dependency-free PNG writer (RGB8, zlib "stored" blocks).

use nes_core::{ntsc, palette, Nes, HEIGHT, WIDTH};

/// Save the current frame: palette colours at 256x240, or with `ntsc` the
/// NTSC filter's output.
pub fn save(nes: &Nes, path: &str, ntsc: bool) -> std::io::Result<()> {
    std::fs::write(path, if ntsc { encode_ntsc(nes) } else { encode_palette(nes) })
}

fn encode_palette(nes: &Nes) -> Vec<u8> {
    let pal = palette::ntsc_palette();
    let rgb: Vec<u8> = nes
        .frame_buffer()
        .iter()
        .flat_map(|&c| {
            let v = pal[usize::from(c & 0x1FF)];
            [(v >> 16) as u8, (v >> 8) as u8, v as u8]
        })
        .collect();
    encode(WIDTH as u32, HEIGHT as u32, &rgb, None)
}

fn encode_ntsc(nes: &Nes) -> Vec<u8> {
    let mut rgba = Vec::new();
    ntsc::NtscFilter::new().render(nes.frame_buffer(), nes.ppu.ntsc_line_phases(), &mut rgba);
    let rgb: Vec<_> = rgba
        .as_chunks::<4>().0.iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    // Two horizontal samples per 8:7 NES pixel give each sample a 4:7 aspect.
    encode(ntsc::OUTPUT_WIDTH as u32, HEIGHT as u32, &rgb, Some((7, 4)))
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = nes_cart::rom::Crc32::new();
    c.update(data);
    c.finish()
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &d in data {
        a = (a + d as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut c = Vec::with_capacity(4 + data.len());
    c.extend_from_slice(kind);
    c.extend_from_slice(data);
    out.extend_from_slice(&c);
    out.extend_from_slice(&crc32(&c).to_be_bytes());
}

/// RGB pixels (3 bytes each) as a PNG file, with an optional pixel aspect.
fn encode(width: u32, height: u32, rgb: &[u8], density: Option<(u32, u32)>) -> Vec<u8> {
    let mut raw = Vec::with_capacity((width as usize * 3 + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter: none
        raw.extend_from_slice(&rgb[y * width as usize * 3..(y + 1) * width as usize * 3]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(block) = chunks.next() {
        z.push(if chunks.peek().is_none() { 1 } else { 0 });
        let len = block.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(block);
    }
    z.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    if let Some((x, y)) = density {
        let mut phys = [0; 9]; // unit 0 specifies a ratio only
        phys[..4].copy_from_slice(&x.to_be_bytes());
        phys[4..8].copy_from_slice(&y.to_be_bytes());
        chunk(&mut out, b"pHYs", &phys);
    }
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}
