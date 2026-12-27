//! The test lists: a text file with one ROM per line,
//! `<path relative to the file> <frames> [tags...]`, `# group` headings and
//! `## comments`.
//!
//! A list decides what a green result means, so nothing in it is guessed or
//! skipped: every mistake is reported with its line and the word it is about,
//! and a list with a mistake is not run at all.

use std::path::{Path, PathBuf};

use crate::args::{hex_number, whole_number};
use crate::script::Script;
use crate::testrom;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Scored,
    /// The ROM has no machine-checkable pass criteria (tag "info").
    Info,
    /// Mutually exclusive hardware-revision variants; at most one can pass (tag "exclusive").
    Exclusive,
}

impl Category {
    pub fn as_str(self) -> &'static str {
        match self {
            Category::Scored => "scored",
            Category::Info => "info",
            Category::Exclusive => "exclusive",
        }
    }
}

/// How a ROM's result is decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Grader {
    /// blargg's `$6000` protocol, or a verdict printed on screen.
    Text,
    /// The screen shows one of the results documented as correct in the
    /// test's source (tag "accept=A,B,...").
    Accept(Vec<String>),
    /// CRC32 of the picture after given numbers of frames, for tests whose
    /// on-screen result was verified visually (tag "crc=XXXXXXXX" for the
    /// last frame, or "crc=120:XXXXXXXX,240:YYYYYYYY"; plus "ntsc" to
    /// checksum the NTSC filter's output instead of palette indices).
    FrameCrc { frames: Vec<(u32, u32)>, ntsc: bool },
    /// Holy Mapperel's board report (tag "holy").
    HolyMapperel,
    /// blargg apu_mixer: the tone and its DMC inverse cancel (tag "mixer").
    ApuMixer,
    /// blargg apu_mixer: fading noise, heard through its DMC inverse (tag "noise").
    Noise,
    /// blargg DMC waveform test (tag "dmc=<case>").
    Dmc(String),
    /// volume_tests: relative channel levels against a hardware reference
    /// file (tag "volume=<file relative to the suite>").
    Volume(PathBuf),
}

/// Whose word a pass is. The reports count these apart, because they are not
/// equally strong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    /// The test program checks the console itself and states the result.
    Rom,
    /// The program prints a value; its documentation says which are right.
    Documented,
    /// We measure the sound; the program can't hear itself.
    Measured,
    /// The picture is the one we looked at once and recorded.
    Recorded,
}

impl Evidence {
    pub const ALL: [Evidence; 4] = [Evidence::Rom, Evidence::Documented, Evidence::Measured, Evidence::Recorded];

    pub fn as_str(self) -> &'static str {
        match self {
            Evidence::Rom => "rom",
            Evidence::Documented => "documented",
            Evidence::Measured => "measured",
            Evidence::Recorded => "recorded",
        }
    }

    pub fn describe(self) -> &'static str {
        match self {
            Evidence::Rom => "decided by the ROM itself",
            Evidence::Documented => "compared with values its documentation gives",
            Evidence::Measured => "measured by us from the sound",
            Evidence::Recorded => "compared with a picture we recorded after looking at it",
        }
    }
}

impl Grader {
    /// The tag that selects it.
    pub fn as_str(&self) -> &'static str {
        match self {
            Grader::Text => "text",
            Grader::Accept(_) => "accept",
            Grader::FrameCrc { .. } => "crc",
            Grader::HolyMapperel => "holy",
            Grader::ApuMixer => "mixer",
            Grader::Noise => "noise",
            Grader::Dmc(_) => "dmc",
            Grader::Volume(_) => "volume",
        }
    }

    pub fn evidence(&self) -> Evidence {
        match self {
            Grader::Text | Grader::HolyMapperel => Evidence::Rom,
            Grader::Accept(_) => Evidence::Documented,
            Grader::ApuMixer | Grader::Noise | Grader::Dmc(_) | Grader::Volume(_) => Evidence::Measured,
            Grader::FrameCrc { .. } => Evidence::Recorded,
        }
    }

    /// Whether the grader heeds "pal" and "input=". A tag it would ignore is a mistake.
    fn takes_pal(&self) -> bool {
        matches!(self, Grader::Text | Grader::Accept(_))
    }

    fn takes_input(&self) -> bool {
        matches!(self, Grader::Text | Grader::Accept(_) | Grader::FrameCrc { .. })
    }
}

#[derive(Debug)]
pub struct SuiteEntry {
    /// Line number in the list, from 1.
    pub line: usize,
    pub group: String,
    pub path: PathBuf,
    pub frames: u32,
    pub category: Category,
    pub grader: Grader,
    /// Run with PAL timing (tag "pal").
    pub pal: bool,
    /// Scripted input (tag "input=...", see `script`).
    pub input: Script,
}

impl SuiteEntry {
    /// Every file the test reads.
    pub fn files(&self) -> Vec<&Path> {
        let mut files = vec![self.path.as_path()];
        if let Grader::Volume(reference) = &self.grader {
            files.push(reference);
        }
        files
    }
}

/// Read a list. The error has one line per mistake: `file:line: "word": what`.
pub fn parse(path: &Path) -> Result<Vec<SuiteEntry>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    parse_text(&text, path.parent().unwrap_or(Path::new("."))).map_err(|mistakes| {
        let lines: Vec<String> = mistakes
            .iter()
            .map(|m| match m.line {
                0 => format!("{}: {}", path.display(), m.what),
                line => format!("{}:{line}: \"{}\": {}", path.display(), m.word, m.what),
            })
            .collect();
        lines.join("\n")
    })
}

/// Every file that a list may be about, also one that can't be parsed: nothing
/// that the command writes must take its place.
pub fn mentioned_files(path: &Path) -> Vec<PathBuf> {
    let text = std::fs::read(path).unwrap_or_default();
    let base = path.parent().unwrap_or(Path::new("."));
    let mut files = vec![path.to_path_buf()];
    for line in String::from_utf8_lossy(&text).lines().filter(|line| !line.trim_start().starts_with('#')) {
        let words = line.split_whitespace().enumerate();
        let names = words.filter_map(|(i, word)| if i == 0 { Some(word) } else { word.strip_prefix("volume=") });
        files.extend(names.map(|name| base.join(name)));
    }
    files
}

#[derive(Debug, PartialEq, Eq)]
struct Mistake {
    /// 0 for the list as a whole.
    line: usize,
    word: String,
    what: String,
}

fn parse_text(text: &str, base: &Path) -> Result<Vec<SuiteEntry>, Vec<Mistake>> {
    let mut group = String::from("misc");
    let mut entries = Vec::new();
    let mut mistakes = Vec::new();
    // What each entry runs, however it is written, to notice one that is
    // listed twice.
    let mut seen: Vec<(usize, String)> = Vec::new();
    let mut lines = 0;
    for (line, text) in text.lines().enumerate().map(|(i, text)| (i + 1, text.trim())) {
        if text.is_empty() || text == "#" || text.starts_with("##") {
            continue;
        }
        if let Some(heading) = text.strip_prefix('#') {
            group = heading.trim().to_string();
            continue;
        }
        lines += 1;
        let mut found = Vec::new();
        let entry = parse_entry(text, base, &mut found);
        if let Some(e) = &entry {
            let same = format!("{:?}", (&e.path, e.frames, &e.grader, e.pal, &e.input));
            if let Some((first, _)) = seen.iter().find(|(_, other)| *other == same) {
                let path = text.split_whitespace().next().unwrap_or_default();
                found.push((path.to_string(), format!("the same test is already in line {first}")));
            }
            seen.push((line, same));
        }
        mistakes.extend(found.into_iter().map(|(word, what)| Mistake { line, word, what }));
        entries.extend(entry.map(|e| SuiteEntry { line, group: group.clone(), ..e }));
    }
    if lines == 0 {
        mistakes.push(Mistake { line: 0, word: String::new(), what: "there is no test in this list".into() });
    }
    if mistakes.is_empty() {
        Ok(entries)
    } else {
        Err(mistakes)
    }
}

/// One line of the list. Mistakes go to `mistakes` as (word, what is wrong);
/// with any of those the entry is not used.
fn parse_entry(text: &str, base: &Path, mistakes: &mut Vec<(String, String)>) -> Option<SuiteEntry> {
    let mut words = text.split_whitespace().peekable();
    let path = words.next()?;
    let mut frames = 0;
    match words.peek() {
        None => mistakes.push((path.into(), "the number of frames is missing".into())),
        // A tag in the second place: check it as one.
        Some(word) if is_tag(word) => {
            mistakes.push((word.to_string(), "the number of frames must come before the tags".into()));
        }
        Some(word) => {
            match whole_number(word) {
                Some(n) if n > 0 => frames = n,
                _ => mistakes.push((word.to_string(), "not a number of frames (1 or more)".into())),
            }
            words.next();
        }
    }
    let (mut category, mut pal, mut ntsc, mut input) = (None, false, false, None);
    let mut grader: Option<(Grader, &str)> = None;
    let mut names: Vec<&str> = Vec::new();
    for tag in words {
        let mut wrong = |what: String| mistakes.push((tag.to_string(), what));
        let (name, value) = tag.split_once('=').map_or((tag, None), |(name, value)| (name, Some(value)));
        if names.contains(&name) {
            wrong(format!("the tag {name} is repeated"));
            continue;
        }
        names.push(name);
        let value = match (TAGS.iter().find(|(n, _)| *n == name), value) {
            (None, _) => {
                wrong("unknown tag".into());
                continue;
            }
            (Some((_, false)), Some(_)) => {
                wrong(format!("the tag {name} takes no value"));
                continue;
            }
            (Some((_, true)), None | Some("")) => {
                wrong(format!("the tag {name} needs a value"));
                continue;
            }
            (Some(_), value) => value.unwrap_or(""),
        };
        let chosen = match name {
            "pal" => {
                pal = true;
                continue;
            }
            "ntsc" => {
                ntsc = true;
                continue;
            }
            "info" | "exclusive" => {
                if category.is_some() {
                    wrong("a test is either info or exclusive".into());
                }
                category = Some(if name == "info" { Category::Info } else { Category::Exclusive });
                continue;
            }
            "input" => {
                match Script::parse(value) {
                    Ok(script) => {
                        // Without a frame count there is already a mistake to report.
                        if let Some(late) = script.beyond(frames).filter(|_| frames > 0) {
                            wrong(late);
                        }
                        input = Some(script);
                    }
                    Err(found) => mistakes.extend(found.into_iter().map(|what| (tag.to_string(), what))),
                }
                continue;
            }
            "crc" => frame_crcs(value, frames).map(|frames| Grader::FrameCrc { frames, ntsc: false }),
            "accept" => accepted_results(value).map(Grader::Accept),
            "holy" => match testrom::holy_mapper(Path::new(path)) {
                Some(_) => Ok(Grader::HolyMapperel),
                None => Err("the file name must start with M and the mapper number".into()),
            },
            "mixer" => Ok(Grader::ApuMixer),
            "noise" => Ok(Grader::Noise),
            "dmc" if DMC_CASES.contains(&value) => Ok(Grader::Dmc(value.into())),
            "dmc" => Err(format!("unknown DMC test (known: {})", DMC_CASES.join(", "))),
            "volume" => Ok(Grader::Volume(base.join(value))),
            _ => Err("this tag is listed but not handled".into()),
        };
        // A second way to grade is a mistake even if one of the two is wrong anyway.
        if let Some(first) = names.iter().find(|n| **n != name && GRADERS.contains(n)) {
            wrong(format!("the test is already graded by {first}"));
        }
        match chosen {
            Ok(chosen) => grader = Some((chosen, tag)),
            Err(what) => mistakes.push((tag.to_string(), what)),
        }
    }
    let graded = names.iter().any(|n| GRADERS.contains(n));
    let mut grader = match grader {
        Some((grader, _)) => grader,
        // Its own mistake is reported; what it would have heeded is unknown.
        None if graded => return None,
        None => Grader::Text,
    };
    let name = grader.as_str();
    if pal && !grader.takes_pal() {
        mistakes.push(("pal".into(), format!("has no effect together with {name}")));
    }
    if input.is_some() && !grader.takes_input() {
        mistakes.push(("input".into(), format!("has no effect together with {name}")));
    }
    match &mut grader {
        Grader::FrameCrc { ntsc: filtered, .. } => *filtered = ntsc,
        _ if ntsc => mistakes.push(("ntsc".into(), "only works together with crc".into())),
        _ => {}
    }
    Some(SuiteEntry {
        line: 0,
        group: String::new(),
        path: base.join(path),
        frames,
        category: category.unwrap_or(Category::Scored),
        grader,
        pal,
        input: input.unwrap_or_default(),
    })
}

/// Every tag, and whether it takes a value.
const TAGS: &[(&str, bool)] = &[
    ("info", false),
    ("exclusive", false),
    ("pal", false),
    ("ntsc", false),
    ("input", true),
    ("accept", true),
    ("crc", true),
    ("holy", false),
    ("mixer", false),
    ("noise", false),
    ("dmc", true),
    ("volume", true),
];

/// The tags that choose a grader; without one the ROM's own verdict counts.
const GRADERS: &[&str] = &["accept", "crc", "holy", "mixer", "noise", "dmc", "volume"];

/// The programs `audio::dmc` can judge.
const DMC_CASES: &[&str] = &["buffer_retained", "latency", "status", "status_irq"];

fn is_tag(word: &str) -> bool {
    let name = word.split('=').next().unwrap_or(word);
    TAGS.iter().any(|(tag, _)| *tag == name)
}

/// `XXXXXXXX` for the last frame, or `frame:XXXXXXXX,...` in rising order,
/// ending with the last frame.
fn frame_crcs(value: &str, frames: u32) -> Result<Vec<(u32, u32)>, String> {
    let crc = |hex: &str| hex_number(hex, 8).ok_or_else(|| format!("\"{hex}\" is not a CRC (8 hex digits)"));
    if !value.contains([':', ',']) {
        return Ok(vec![(frames, crc(value)?)]);
    }
    let mut list: Vec<(u32, u32)> = Vec::new();
    for item in value.split(',') {
        let (frame, hex) = item.split_once(':').ok_or_else(|| format!("\"{item}\" is not frame:CRC"))?;
        let frame = whole_number(frame)
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("\"{frame}\" is not a frame number (1 or more)"))?;
        if list.last().is_some_and(|&(before, _)| before >= frame) {
            return Err(format!("frame {frame} does not come after the one before it"));
        }
        list.push((frame, crc(hex)?));
    }
    match list.last() {
        // With a bad frame count there is already a mistake to report.
        Some(&(last, _)) if last != frames && frames > 0 => {
            Err(format!("the last checksum is for frame {last}, but the run has {frames} frames"))
        }
        _ => Ok(list),
    }
}

fn accepted_results(value: &str) -> Result<Vec<String>, String> {
    let results: Vec<String> = value.split(',').map(String::from).collect();
    if results.iter().any(String::is_empty) {
        return Err("an accepted result is empty".into());
    }
    if let Some(twice) = (1..results.len()).find(|&i| results[..i].contains(&results[i])) {
        return Err(format!("\"{}\" is listed twice", results[twice]));
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Vec<SuiteEntry>, Vec<Mistake>> {
        parse_text(text, Path::new("lists"))
    }

    fn one(line: &str) -> SuiteEntry {
        let mut entries = read(line).unwrap_or_else(|e| panic!("{line}: {e:?}"));
        assert_eq!(entries.len(), 1, "{line}");
        entries.remove(0)
    }

    #[test]
    fn headings_comments_and_plain_entries() {
        let list = read("a.nes 5\n\n# CPU tests\n## why it is here\n  b.nes 600 pal  \n#\nsub/c.nes 7 info\n").unwrap();
        let got: Vec<_> = list.iter().map(|e| (e.line, e.group.as_str(), e.frames, e.pal, e.category)).collect();
        assert_eq!(
            got,
            [
                (1, "misc", 5, false, Category::Scored),
                (5, "CPU tests", 600, true, Category::Scored),
                (7, "CPU tests", 7, false, Category::Info)
            ]
        );
        assert!(list.iter().all(|e| e.grader == Grader::Text));
        assert_eq!(list[2].path, Path::new("lists").join("sub/c.nes"));
    }

    #[test]
    fn every_tag_in_its_good_form() {
        let crc = |list: &[(u32, u32)], ntsc| Grader::FrameCrc { frames: list.to_vec(), ntsc };
        assert_eq!(one("a.nes 9 crc=0123abCD").grader, crc(&[(9, 0x0123_ABCD)], false));
        assert_eq!(one("a.nes 9 ntsc crc=00000000").grader, crc(&[(9, 0)], true));
        assert_eq!(one("a.nes 9 crc=2:00000001,9:FFFFFFFF").grader, crc(&[(2, 1), (9, !0)], false));
        assert_eq!(one("a.nes 9 crc=9:00000001").grader, crc(&[(9, 1)], false));
        assert_eq!(one("a.nes 9 accept=1F,2E").grader, Grader::Accept(vec!["1F".into(), "2E".into()]));
        assert_eq!(one("x/M78.3_P128K.nes 9 holy").grader, Grader::HolyMapperel);
        assert_eq!(one("a.nes 9 mixer").grader, Grader::ApuMixer);
        for case in DMC_CASES {
            assert_eq!(one(&format!("a.nes 9 dmc={case}")).grader, Grader::Dmc(case.to_string()));
        }
        let volume = one("a.nes 9 volume=ref.txt");
        assert_eq!(volume.grader, Grader::Volume(Path::new("lists").join("ref.txt")));
        assert_eq!(volume.files().len(), 2);
        assert_eq!(one("a.nes 9 exclusive").category, Category::Exclusive);
        assert_eq!(one("a.nes 9 input=0=A;8=").input, Script::parse("0=A;8=").unwrap());
        // Combinations that make sense.
        one("a.nes 9 pal input=0=A accept=X info");
        one("a.nes 9 input=0=K0:100 crc=00000001 ntsc exclusive");
    }

    #[test]
    fn every_bad_line_is_reported_with_the_word_and_the_reason() {
        for (line, word, hint) in [
            ("a.nes", "a.nes", "number of frames is missing"),
            ("a.nes info", "info", "must come before"),
            ("a.nes crc=00000001", "crc=00000001", "must come before"),
            ("a.nes abc", "abc", "not a number of frames"),
            ("a.nes 0", "0", "not a number of frames"),
            ("a.nes -5", "-5", "not a number of frames"),
            ("a.nes +5", "+5", "not a number of frames"),
            ("a.nes 5x", "5x", "not a number of frames"),
            ("a.nes 4294967296", "4294967296", "not a number of frames"),
            ("a.nes 5 mixre", "mixre", "unknown tag"),
            ("a.nes 5 visual", "visual", "unknown tag"),
            ("a.nes 5 Info", "Info", "unknown tag"),
            ("a.nes 5 frob=1", "frob=1", "unknown tag"),
            ("a.nes 5 6", "6", "unknown tag"),
            ("a.nes 5 =1", "=1", "unknown tag"),
            ("a.nes 5 pal pal", "pal", "repeated"),
            ("a.nes 5 crc=00000000 crc=00000001", "crc=00000001", "repeated"),
            ("a.nes 5 info=1", "info=1", "takes no value"),
            ("a.nes 5 mixer=", "mixer=", "takes no value"),
            ("a.nes 5 crc", "crc", "needs a value"),
            ("a.nes 5 crc=", "crc=", "needs a value"),
            ("a.nes 5 accept=", "accept=", "needs a value"),
            ("a.nes 5 input=", "input=", "needs a value"),
            ("a.nes 5 dmc=", "dmc=", "needs a value"),
            ("a.nes 5 volume", "volume", "needs a value"),
            ("a.nes 5 crc=oops", "crc=oops", "not a CRC"),
            ("a.nes 5 crc=1234567", "crc=1234567", "not a CRC"),
            ("a.nes 5 crc=123456789", "crc=123456789", "not a CRC"),
            ("a.nes 5 crc=+1234567", "crc=+1234567", "not a CRC"),
            ("a.nes 5 crc=5:oops", "crc=5:oops", "not a CRC"),
            ("a.nes 5 crc=00000001,00000002", "crc=00000001,00000002", "not frame:CRC"),
            ("a.nes 5 crc=2:00000001,", "crc=2:00000001,", "not frame:CRC"),
            ("a.nes 5 crc=0:00000001,5:00000001", "crc=0:00000001,5:00000001", "not a frame number"),
            ("a.nes 5 crc=3:00000001,3:00000002", "crc=3:00000001,3:00000002", "does not come after"),
            ("a.nes 5 crc=3:00000001", "crc=3:00000001", "the run has 5 frames"),
            ("a.nes 5 crc=6:00000001", "crc=6:00000001", "the run has 5 frames"),
            ("a.nes 5 accept=A,", "accept=A,", "empty"),
            ("a.nes 5 accept=,A", "accept=,A", "empty"),
            ("a.nes 5 accept=A,B,A", "accept=A,B,A", "listed twice"),
            ("a.nes 5 dmc=latncy", "dmc=latncy", "unknown DMC test"),
            ("a.nes 5 holy", "holy", "mapper number"),
            ("a.nes 5 info exclusive", "exclusive", "either"),
            ("a.nes 5 mixer accept=A", "accept=A", "already graded by mixer"),
            ("a.nes 5 crc=00000001 mixer", "mixer", "already graded by crc"),
            ("a.nes 5 ntsc", "ntsc", "only works together with crc"),
            ("a.nes 5 mixer ntsc", "ntsc", "only works together with crc"),
            ("a.nes 5 pal crc=00000001", "pal", "no effect together with crc"),
            ("a.nes 5 mixer pal", "pal", "no effect together with mixer"),
            ("a.nes 5 dmc=latency pal", "pal", "no effect together with dmc"),
            ("M1_x.nes 5 holy input=0=A", "input", "no effect together with holy"),
            ("a.nes 5 volume=x input=0=A", "input", "no effect together with volume"),
            ("a.nes 5 input=0=Q", "input=0=Q", "unknown button"),
            ("a.nes 5 input=xx=A", "input=xx=A", "not a frame number"),
            ("a.nes 5 input=0=K0:300", "input=0=K0:300", "knob position"),
            ("a.nes 5 input=0=K3:3", "input=0=K3:3", "not a port"),
            ("a.nes 5 input=5=A", "input=5=A", "after the last frame"),
            ("a.nes 5 input=1=A;1=B", "input=1=A;1=B", "already has a value"),
        ] {
            let found = read(line).err().unwrap_or_else(|| panic!("accepted: {line}"));
            assert_eq!(found.len(), 1, "{line}: {found:?}");
            assert!(found[0].line == 1 && found[0].word == word && found[0].what.contains(hint), "{line}: {found:?}");
        }
    }

    #[test]
    fn all_mistakes_are_reported_not_only_the_first() {
        let list = "# good\na.nes 5\nb.nes x mixre crc=1\n\nc.nes 0 info pal=2 input=0=Q;1=Z\nd.nes 9 holy mixer\n";
        let found: Vec<_> = read(list).unwrap_err().into_iter().map(|m| (m.line, m.word)).collect();
        let want = [
            (3, "x"),
            (3, "mixre"),
            (3, "crc=1"),
            (5, "0"),
            (5, "pal=2"),
            (5, "input=0=Q;1=Z"),
            (5, "input=0=Q;1=Z"),
            (6, "holy"),
            (6, "mixer"),
        ];
        assert_eq!(found, want.map(|(line, word)| (line, word.to_string())));
    }

    #[test]
    fn the_same_test_twice_is_a_mistake() {
        let found = read("a.nes 5 pal input=0=A\nb.nes 5\na.nes 5 input=0=A pal info").unwrap_err();
        assert_eq!((found.len(), found[0].line, found[0].word.as_str()), (1, 3, "a.nes"));
        assert!(found[0].what.contains("line 1"));
        // Other frames, input or checksums make it another scenario.
        assert_eq!(read("a.nes 5\na.nes 6\na.nes 5 input=0=A\na.nes 5 crc=00000001").unwrap().len(), 4);
    }

    #[test]
    fn a_list_without_a_test_is_a_mistake() {
        for text in ["", "\n\n", "# only a heading\n## and a comment\n"] {
            assert!(read(text).unwrap_err()[0].what.contains("no test"), "{text:?}");
        }
    }

    #[test]
    fn mistakes_name_the_file_and_the_line() {
        let path = std::env::temp_dir().join(format!("nes-headless-list-{}.txt", std::process::id()));
        std::fs::write(&path, "# x\na.nes 5 mixre\n").unwrap();
        let e = parse(&path).unwrap_err();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(e, format!("{}:2: \"mixre\": unknown tag", path.display()));
        assert!(parse(&path).unwrap_err().contains(&path.display().to_string()), "a missing list is an error");
    }

    #[test]
    fn tags_and_graders_belong_together() {
        assert!(GRADERS.iter().all(|g| TAGS.iter().any(|(t, _)| t == g)));
        // Every tag in the table is handled (a mistake about its value is fine).
        for &(tag, value) in TAGS {
            let word = if value { format!("{tag}=x") } else { tag.to_string() };
            let found = read(&format!("a.nes 5 {word}")).err().unwrap_or_default();
            assert!(found.iter().all(|m| !m.what.contains("not handled")), "{tag}");
        }
    }

    #[test]
    fn the_real_lists_are_free_of_mistakes() {
        for name in ["suite.txt", "tasvideos.txt", "games.txt"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests").join(name);
            let entries = parse(&path).unwrap_or_else(|e| panic!("{e}"));
            assert!(entries.iter().any(|e| e.category == Category::Scored), "{name}");
        }
    }

    #[test]
    fn another_way_to_write_a_test_does_not_make_another_test() {
        for same in ["a.nes 060 crc=3bd430e6", "a.nes 60 info crc=3BD430E6", "a.nes 60 crc=60:3BD430E6"] {
            assert!(read(&format!("a.nes 60 crc=3BD430E6\n{same}\n")).is_err(), "{same}");
        }
        assert!(read("a.nes 60 crc=3BD430E6\na.nes 61 crc=3BD430E6\na.nes 60 crc=3BD430E6 input=1=A\n").is_ok());
    }

    #[test]
    fn a_list_names_its_files_even_if_it_has_mistakes() {
        let folder = std::env::temp_dir().join(format!("nes-headless-mentioned-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let list = folder.join("list.txt");
        std::fs::write(&list, "# c.nes\na.nes\n  b.nes 60 volume=ref.txt bad\n").unwrap();
        assert_eq!(mentioned_files(&list), ["list.txt", "a.nes", "b.nes", "ref.txt"].map(|name| folder.join(name)));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
