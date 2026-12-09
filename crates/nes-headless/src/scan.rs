//! `scan`: run every game in a folder, several at a time, and report which
//! ones start and draw a picture. With `--shots`, also save each game's last
//! frame for checking by eye or comparing two builds.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use crate::json;
use crate::script::Script;

pub struct ScanOptions<'a> {
    pub frames: u32,
    pub json: Option<&'a str>,
    /// Applied to every game, e.g. tapping Start to get past title screens.
    pub input: Script,
    /// Directory for a PNG of each game's last frame, named by its index in the listing.
    pub shots: Option<&'a str>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Verdict {
    Runs,
    BlankScreen,
    CpuJam,
    Unsupported,
    BadRom,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Verdict::Runs => "runs",
            Verdict::BlankScreen => "blank-screen",
            Verdict::CpuJam => "cpu-jam",
            Verdict::Unsupported => "unsupported",
            Verdict::BadRom => "bad-rom",
        }
    }
}

struct ScanRow {
    name: String,
    /// iNES mapper number (20 for disk images), or -1 if the header is unreadable.
    mapper: i32,
    verdict: Verdict,
    detail: String,
}

pub fn run(dir: &Path, opts: &ScanOptions) -> ExitCode {
    let mut files = Vec::new();
    collect_games(dir, &mut files);
    files.sort();
    if let Some(d) = opts.shots {
        let _ = std::fs::create_dir_all(d);
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(files.len().max(1));
    let next = AtomicUsize::new(0);
    let rows: Vec<Mutex<Option<ScanRow>>> = files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(i) else { break };
                *rows[i].lock().unwrap() = Some(scan_one(dir, file, i, opts));
            });
        }
    });
    let mut lines = Vec::new();
    let mut tally = [0usize; 5];
    for (i, row) in rows.into_iter().enumerate() {
        let Some(r) = row.into_inner().unwrap() else { continue };
        tally[r.verdict as usize] += 1;
        let verdict = r.verdict.as_str();
        println!("{i:03} {verdict:<12} mapper={:<4} {}  {}", r.mapper, r.name, r.detail);
        lines.push(format!(
            "    {{\"index\": {i}, \"rom\": \"{}\", \"mapper\": {}, \"verdict\": \"{verdict}\", \"detail\": \"{}\"}}",
            json::escape(&r.name),
            r.mapper,
            json::escape(&r.detail)
        ));
    }
    let (ok, unsupported, bad) =
        (tally[Verdict::Runs as usize], tally[Verdict::Unsupported as usize], tally[Verdict::BadRom as usize]);
    println!(
        "\n{} ROMs: {ok} run, {unsupported} unsupported mapper, {bad} bad image, {} other problems",
        files.len(),
        files.len() - ok - unsupported - bad
    );
    if let Some(j) = opts.json {
        let _ = std::fs::write(j, format!("{{\n  \"roms\": [\n{}\n  ]\n}}\n", lines.join(",\n")));
    }
    ExitCode::SUCCESS
}

fn scan_one(dir: &Path, file: &Path, index: usize, opts: &ScanOptions) -> ScanRow {
    let name = file.strip_prefix(dir).unwrap_or(file).to_string_lossy().replace('\\', "/");
    let data = match std::fs::read(file) {
        Ok(d) => d,
        Err(e) => return ScanRow { name, mapper: -1, verdict: Verdict::BadRom, detail: e.to_string() },
    };
    let mapper = if nes_core::is_disk_image(&data) {
        20
    } else {
        nes_cart::parse_rom(&data).map_or(-1, |h| i32::from(h.mapper))
    };
    let mut nes = match nes_core::load_game_at(file, &data) {
        Ok(nes) => nes,
        Err(e) => {
            let detail = e.to_string();
            let verdict = if detail.contains("unsupported mapper") { Verdict::Unsupported } else { Verdict::BadRom };
            return ScanRow { name, mapper, verdict, detail };
        }
    };
    opts.input.connect_devices(&mut nes);
    // Count how often the picture changes, sampled every half second.
    let mut changes = 0;
    let mut prev: Vec<u16> = Vec::new();
    for frame in 0..opts.frames {
        opts.input.apply(&mut nes, frame);
        nes.run_frame();
        if nes.jammed {
            break;
        }
        if frame % 30 == 0 {
            if nes.frame_buffer() != prev.as_slice() {
                changes += 1;
                prev = nes.frame_buffer().to_vec();
            }
        }
    }
    let mut seen = [false; 512];
    for &c in nes.frame_buffer() {
        seen[usize::from(c) & 0x1FF] = true;
    }
    let colors = seen.iter().filter(|&&s| s).count();
    let verdict = if nes.jammed {
        Verdict::CpuJam
    } else if colors <= 1 {
        Verdict::BlankScreen
    } else {
        Verdict::Runs
    };
    if let Some(d) = opts.shots {
        let _ = crate::png::save(&nes, &format!("{d}/{index:03}.png"), false);
    }
    ScanRow { name, mapper, verdict, detail: format!("colors={colors} screen_changes={changes} pc={:04X}", nes.pc) }
}

/// Every file under `dir` (skipping hidden ones) with a .nes extension, an
/// iNES header or a Famicom Disk System image.
fn collect_games(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for p in entries.flatten().map(|e| e.path()) {
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        if p.is_dir() {
            collect_games(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("nes")) || has_game_header(&p) {
            out.push(p);
        }
    }
}

fn has_game_header(p: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 16];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && (&head[..4] == b"NES\x1a" || nes_core::is_disk_image(&head))
}
