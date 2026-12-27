//! `scan`: run every game in a folder, several at a time, and report which
//! ones start and draw a picture. With `--shots`, also save each game's last
//! frame for checking by eye or comparing two builds.
//!
//! This is a survey, not a test: the exit code says whether every game was
//! tried, the table what happened to it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use nes_core::Refusal;

use crate::script::Script;
use crate::{json, report};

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
    /// The file itself could not be read, so nothing is known about the game.
    Unreadable,
}

impl Verdict {
    fn as_str(self) -> &'static str {
        match self {
            Verdict::Runs => "runs",
            Verdict::BlankScreen => "blank-screen",
            Verdict::CpuJam => "cpu-jam",
            Verdict::Unsupported => "unsupported",
            Verdict::BadRom => "bad-rom",
            Verdict::Unreadable => "unreadable",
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

pub fn run(dir: &Path, opts: &ScanOptions) -> Result<(), String> {
    let mut files = Vec::new();
    let mut problems = Vec::new();
    collect_games(dir, &mut files, &mut problems, &mut HashSet::new());
    files.sort();
    let [json_out] = report::prepare([opts.json], &files)?;
    if files.is_empty() {
        problems.push(format!("{}: no game found", dir.display()));
        return Err(problems.join("\n"));
    }
    if let Some(d) = opts.shots {
        empty_shots_folder(Path::new(d))?;
    }
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(files.len());
    let next = AtomicUsize::new(0);
    let failed_shots = Mutex::new(Vec::new());
    let rows: Vec<Mutex<Option<ScanRow>>> = files.iter().map(|_| Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(file) = files.get(i) else { break };
                let (row, nes) = scan_one(dir, file, opts);
                if let (Some(d), Some(nes)) = (opts.shots, &nes) {
                    let path = Path::new(d).join(format!("{i:03}.png"));
                    if let Err(e) = std::fs::write(&path, crate::png::picture(nes, false)) {
                        failed_shots.lock().unwrap().push(format!("{}: can't be written: {e}", path.display()));
                    }
                }
                *rows[i].lock().unwrap() = Some(row);
            });
        }
    });
    let rows: Vec<ScanRow> = rows.into_iter().filter_map(|row| row.into_inner().unwrap()).collect();
    let mut lines = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let verdict = r.verdict.as_str();
        println!("{i:03} {verdict:<12} mapper={:<4} {}  {}", r.mapper, r.name, r.detail);
        if r.verdict == Verdict::Unreadable {
            problems.push(format!("{}: {}", r.name, r.detail));
        }
        lines.push(format!(
            "    {{\"index\": {i}, \"rom\": \"{}\", \"mapper\": {}, \"verdict\": \"{verdict}\", \"detail\": \"{}\"}}",
            json::escape(&r.name),
            r.mapper,
            json::escape(&r.detail)
        ));
    }
    let count = |v: Verdict| rows.iter().filter(|r| r.verdict == v).count();
    let (ok, unsupported, bad) = (count(Verdict::Runs), count(Verdict::Unsupported), count(Verdict::BadRom));
    println!(
        "\n{} ROMs: {ok} run, {unsupported} unsupported mapper, {bad} bad image, {} other problems",
        files.len(),
        files.len() - ok - unsupported - bad
    );
    problems.append(&mut failed_shots.into_inner().unwrap());
    let problem_list: Vec<String> = problems.iter().map(|p| format!("\"{}\"", json::escape(p))).collect();
    report::write(json_out, || {
        format!(
            "{{\n  \"tool\": \"nes-headless\",\n  \"version\": \"{}\",\n  \"frames\": {},\n  \"problems\": [{}],\n  \"roms\": [\n{}\n  ]\n}}\n",
            env!("CARGO_PKG_VERSION"),
            opts.frames,
            problem_list.join(", "),
            lines.join(",\n")
        )
        .into_bytes()
    })?;
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// Written into a `--shots` folder, so that a later scan knows the numbered
/// pictures in it are its own to remove.
const SHOTS_NOTE: &str = "scan.txt";
const SHOTS_NOTE_TEXT: &str = "nes-headless scan writes its pictures here and removes them on the next scan.\n";

/// Make the folder ready: pictures of an earlier scan would pass for those of
/// this one, but numbered pictures from anywhere else are not ours to delete.
fn empty_shots_folder(dir: &Path) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("{}: can't be used for pictures: {e}", dir.display());
    std::fs::create_dir_all(dir).map_err(failed)?;
    let mut old = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let numbered = stem.len() >= 3 && stem.bytes().all(|b| b.is_ascii_digit());
        if numbered && path.extension().is_some_and(|x| x == "png") {
            old.push(path);
        }
    }
    let note = dir.join(SHOTS_NOTE);
    let ours = match std::fs::read(&note) {
        Ok(text) if String::from_utf8_lossy(&text).trim_end() == SHOTS_NOTE_TEXT.trim_end() => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        _ => return Err(format!("{}: is not from a scan; use another folder", note.display())),
    };
    if !old.is_empty() && !ours {
        return Err(format!("{}: has numbered pictures that are not from a scan; use another folder", dir.display()));
    }
    for path in old {
        std::fs::remove_file(&path).map_err(|e| format!("{}: can't be removed: {e}", path.display()))?;
    }
    std::fs::write(note, SHOTS_NOTE_TEXT).map_err(failed)
}

fn scan_one(dir: &Path, file: &Path, opts: &ScanOptions) -> (ScanRow, Option<nes_core::Nes>) {
    let name = file.strip_prefix(dir).unwrap_or(file).to_string_lossy().replace('\\', "/");
    let data = match std::fs::read(file) {
        Ok(d) => d,
        Err(e) => return (ScanRow { name, mapper: -1, verdict: Verdict::Unreadable, detail: e.to_string() }, None),
    };
    let mapper = if nes_core::is_disk_image(&data) {
        20
    } else {
        nes_cart::parse_rom(&data).map_or(-1, |h| i32::from(h.mapper))
    };
    let mut nes = match nes_core::load_game_at(file, &data) {
        Ok(nes) => nes,
        Err(e) => {
            let verdict = match nes_core::refusal(&data) {
                Some(Refusal::UnsupportedBoard { .. } | Refusal::OtherConsole(_)) => Verdict::Unsupported,
                _ => Verdict::BadRom,
            };
            return (ScanRow { name, mapper, verdict, detail: e.to_string() }, None);
        }
    };
    opts.input.connect_devices(&mut nes);
    // Count how often the picture changes, sampled every half second, and
    // when it last did: a game that stopped long before the end may hang.
    let mut changes = 0;
    let mut last_change = 0;
    let mut prev: Vec<u16> = Vec::new();
    for frame in 0..opts.frames {
        opts.input.apply(&mut nes, frame);
        nes.run_frame();
        if nes.jammed {
            break;
        }
        if frame % 30 == 0
            && nes.frame_buffer() != prev.as_slice() {
                changes += 1;
                last_change = frame;
                prev = nes.frame_buffer().to_vec();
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
    let detail = format!("colors={colors} screen_changes={changes} last_change={last_change} pc={:04X}", nes.pc);
    (ScanRow { name, mapper, verdict, detail }, Some(nes))
}

/// Every file under `dir` (skipping hidden ones) with a .nes extension, an
/// iNES header or a Famicom Disk System image. What can't be read is a problem.
/// `seen` has the folders so far: a link can lead back to one of them.
fn collect_games(dir: &Path, out: &mut Vec<PathBuf>, problems: &mut Vec<String>, seen: &mut HashSet<PathBuf>) {
    if !seen.insert(dir.canonicalize().unwrap_or(dir.to_path_buf())) {
        return;
    }
    let entries = match std::fs::read_dir(dir).and_then(|entries| entries.collect::<Result<Vec<_>, _>>()) {
        Ok(entries) => entries,
        Err(e) => return problems.push(format!("{}: {e}", dir.display())),
    };
    for p in entries.into_iter().map(|e| e.path()) {
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        let what = std::fs::metadata(&p);
        if what.as_ref().is_ok_and(|what| what.is_dir()) {
            collect_games(&p, out, problems, seen);
        } else if what.is_ok_and(|what| !what.is_file()) {
            // A pipe or a device: reading it might never end.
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
