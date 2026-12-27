//! `suite`: run a test list and report what its results are worth.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub use crate::list::{parse, Category, Evidence, Grader, SuiteEntry};
use crate::testrom::{self, TestResult};
use crate::{audio, json, report, sha256};

pub struct SuiteOptions<'a> {
    pub json: Option<&'a str>,
    pub md: Option<&'a str>,
    /// Run only entries whose path or group contains this.
    pub filter: Option<&'a str>,
    /// Allow a run without any scored test.
    pub observe: bool,
}

/// One test that was run.
struct Row<'a> {
    entry: &'a SuiteEntry,
    result: TestResult,
    /// Identifies the ROM's contents; `None` if it could not be read.
    sha256: Option<String>,
}

/// What a set of tests consists of. One ROM can appear in several scenarios
/// (other input or another frame), and one program under several paths.
#[derive(Default)]
pub struct Counts {
    pub scenarios: usize,
    pub files: BTreeSet<String>,
    pub contents: BTreeSet<String>,
}

impl Counts {
    pub fn add(&mut self, entry: &SuiteEntry, sha256: Option<&str>) {
        self.scenarios += 1;
        self.files.insert(entry.path.to_string_lossy().replace('\\', "/"));
        self.contents.extend(sha256.map(String::from));
    }

    pub fn describe(&self) -> String {
        format!("{} scenarios, {} ROM files, {} different ROMs", self.scenarios, self.files.len(), self.contents.len())
    }

    fn json(&self) -> String {
        format!(
            "{{\"scenarios\": {}, \"files\": {}, \"contents\": {}}}",
            self.scenarios,
            self.files.len(),
            self.contents.len()
        )
    }
}

fn grade(e: &SuiteEntry) -> TestResult {
    match &e.grader {
        Grader::Text => testrom::run(&e.path, e.frames, e.pal, &e.input).0,
        Grader::Accept(results) => testrom::run_accept(&e.path, e.frames, e.pal, &e.input, results),
        Grader::FrameCrc { frames, ntsc } => testrom::run_frame_crc(&e.path, frames, &e.input, *ntsc),
        Grader::HolyMapperel => testrom::run_holy_mapperel(&e.path, e.frames),
        Grader::Dmc(case) => audio::dmc::run(&e.path, e.frames, case, e.pal),
        Grader::ApuMixer => audio::run_apu_mixer(&e.path, e.frames),
        Grader::Noise => audio::noise::run(&e.path, e.frames),
        Grader::Volume(reference) => audio::run_volume_test(&e.path, e.frames, reference),
    }
}

/// The SHA-256 of a file, or `None` if it can't be read.
pub fn file_sha256(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|data| sha256::hex(&data))
}

/// Everything a run says about itself, for the terminal and both reports.
struct Summary<'a> {
    list: &'a Path,
    filter: Option<&'a str>,
    rows: Vec<Row<'a>>,
    passed: usize,
    scored: usize,
    /// Reasons why the run as a whole failed.
    problems: Vec<String>,
}

impl<'a> Summary<'a> {
    fn new(list: &'a Path, opts: &SuiteOptions<'a>, rows: Vec<Row<'a>>) -> Summary<'a> {
        let scored = rows.iter().filter(|r| r.entry.category == Category::Scored).count();
        let passed = rows.iter().filter(|r| r.entry.category == Category::Scored && r.result.passed()).count();
        let mut problems = Vec::new();
        if rows.is_empty() {
            problems.push("no test matches the filter".into());
        } else if scored == 0 && !opts.observe {
            problems.push("no scored tests were run, so nothing is proved (--observe allows this)".into());
        }
        if passed < scored {
            problems.push(format!("{} of {scored} scored tests did not pass:", scored - passed));
        }
        for r in rows.iter().filter(|r| r.entry.category == Category::Scored && !r.result.passed()) {
            problems.push(format!("line {}: {}: {}", r.entry.line, r.entry.path.display(), r.result.status_str()));
        }
        // An observation is only one if the ROM ran.
        for r in rows.iter().filter(|r| r.entry.category != Category::Scored && !r.result.ran()) {
            problems.push(format!("line {}: {}: {}", r.entry.line, r.entry.path.display(), r.result.status_str()));
        }
        Summary { list, filter: opts.filter, rows, passed, scored, problems }
    }

    fn verdict(&self) -> &'static str {
        match (self.problems.is_empty(), self.scored) {
            (false, _) => "FAILED",
            (true, 0) => "NO SCORED TESTS",
            (true, _) => "PASSED",
        }
    }

    fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        self.rows.iter().for_each(|r| counts.add(r.entry, r.sha256.as_deref()));
        counts
    }

    /// Scored and passed scenarios for each kind of evidence that occurs.
    fn by_evidence(&self) -> BTreeMap<Evidence, (usize, usize)> {
        let mut kinds = BTreeMap::new();
        for r in self.rows.iter().filter(|r| r.entry.category == Category::Scored) {
            let (passed, scored) = kinds.entry(r.entry.grader.evidence()).or_insert((0, 0));
            *passed += usize::from(r.result.passed());
            *scored += 1;
        }
        kinds
    }

    /// The summary as lines of text, the same for the terminal and Markdown.
    fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("{}/{} scored tests passed", self.passed, self.scored)];
        lines.extend(self.by_evidence().iter().map(|(e, (passed, scored))| format!("{passed}/{scored} {}", e.describe())));
        lines.push(format!("run: {}, {} of the scenarios not scored", self.counts().describe(), self.rows.len() - self.scored));
        if let Some(filter) = self.filter {
            lines.push(format!("only the tests matching \"{filter}\", not the whole list"));
        }
        lines
    }

    fn json(&self) -> String {
        let base = self.list.parent().unwrap_or(Path::new("."));
        let optional = |text: Option<&str>| text.map_or("null".into(), |t| format!("\"{}\"", json::escape(t)));
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|Row { entry: e, result: r, sha256 }| {
                format!(
                    "    {{\"line\": {}, \"group\": \"{}\", \"category\": \"{}\", \"rom\": \"{}\", \"sha256\": {}, \"grader\": \"{}\", \"evidence\": \"{}\", \"status\": \"{}\", \"passed\": {}, \"frames\": {}, \"frame_limit\": {}, \"method\": \"{}\", \"text\": \"{}\"}}",
                    e.line,
                    json::escape(&e.group),
                    e.category.as_str(),
                    json::escape(&relative(&r.path, base)),
                    optional(sha256.as_deref()),
                    e.grader.as_str(),
                    e.grader.evidence().as_str(),
                    json::escape(&r.status_str()),
                    r.passed(),
                    r.frames,
                    e.frames,
                    r.method,
                    json::escape(r.text.trim()),
                )
            })
            .collect();
        let evidence: Vec<String> = self
            .by_evidence()
            .iter()
            .map(|(e, (passed, scored))| format!("\"{}\": {{\"passed\": {passed}, \"scored\": {scored}}}", e.as_str()))
            .collect();
        let problems: Vec<String> = self.problems.iter().map(|p| format!("\"{}\"", json::escape(p))).collect();
        format!(
            "{{\n  \"tool\": \"nes-headless\",\n  \"version\": \"{}\",\n  \"list\": \"{}\",\n  \"list_sha256\": {},\n  \"filter\": {},\n  \"verdict\": \"{}\",\n  \"problems\": [{}],\n  \"results\": [\n{}\n  ],\n  \"passed\": {},\n  \"scored\": {},\n  \"total_roms\": {},\n  \"distinct\": {},\n  \"evidence\": {{{}}}\n}}\n",
            env!("CARGO_PKG_VERSION"),
            json::escape(&file_name(self.list)),
            optional(file_sha256(self.list).as_deref()),
            optional(self.filter),
            self.verdict(),
            problems.join(", "),
            rows.join(",\n"),
            self.passed,
            self.scored,
            self.rows.len(),
            self.counts().json(),
            evidence.join(", "),
        )
    }

    fn markdown(&self) -> String {
        let base = self.list.parent().unwrap_or(Path::new("."));
        let mut s = format!(
            "# Test ROM results: {}\n\n**{}** (nes-headless {})\n\n",
            file_name(self.list),
            self.verdict(),
            env!("CARGO_PKG_VERSION")
        );
        for line in self.lines().iter().chain(&self.problems) {
            s.push_str(&format!("- {}\n", markdown_text(line)));
        }
        let mut group = None;
        for r in &self.rows {
            let e = r.entry;
            if group != Some(&e.group) {
                s.push_str(&format!("\n## {}\n\n| ROM | Graded by | Result |\n|---|---|---|\n", markdown_text(&e.group)));
                group = Some(&e.group);
            }
            let note = match e.category {
                Category::Info => " (informational, not scored)",
                Category::Exclusive => " (revision variant, not scored)",
                Category::Scored => "",
            };
            let verdict = markdown_text(&r.result.status_str());
            s.push_str(&format!("| `{}` | {} | {verdict}{note} |\n", relative(&e.path, base), e.grader.as_str()));
        }
        s
    }
}

fn relative(path: &Path, base: &Path) -> String {
    path.strip_prefix(base).unwrap_or(path).to_string_lossy().replace('\\', "/")
}

pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Text that can't break out of a table cell or a list item.
pub fn markdown_text(s: &str) -> String {
    s.replace(['\r', '\n'], " ").replace('|', "\\|")
}

/// Run the list. It passes if every scored test passes, at least one was
/// run, the unscored ones could be observed and the reports were written.
pub fn run(list: &Path, opts: &SuiteOptions) -> Result<(), String> {
    let [json_out, md_out] = report::prepare([opts.json, opts.md], &crate::list::mentioned_files(list))?;
    let entries = parse(list)?;
    let mut rows = Vec::new();
    for entry in &entries {
        if opts.filter.is_some_and(|f| !entry.path.to_string_lossy().contains(f) && !entry.group.contains(f)) {
            continue;
        }
        let result = grade(entry);
        let note = if entry.category == Category::Scored { "" } else { entry.category.as_str() };
        println!("{} {note}", result.summary_line());
        rows.push(Row { entry, result, sha256: file_sha256(&entry.path) });
    }
    let summary = Summary::new(list, opts, rows);
    println!("\n{}", summary.lines().join("\n"));
    println!("{}: {}", file_name(list), summary.verdict());
    let json_written = report::write(json_out, || summary.json().into_bytes());
    let md_written = report::write(md_out, || summary.markdown().into_bytes());
    json_written.and(md_written)?;
    if summary.problems.is_empty() {
        Ok(())
    } else {
        Err(summary.problems.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testrom::Status;

    fn entry(path: &str, category: Category, grader: Grader) -> SuiteEntry {
        SuiteEntry {
            line: 7,
            group: "a | b".into(),
            path: Path::new("lists").join(path),
            frames: 60,
            category,
            grader,
            pal: false,
            input: Default::default(),
        }
    }

    fn row<'a>(entry: &'a SuiteEntry, status: Status, contents: &str) -> Row<'a> {
        let mut result = TestResult::new(&entry.path, "screen");
        result.status = status;
        Row { entry, result, sha256: Some(contents.into()) }
    }

    const PLAIN: SuiteOptions = SuiteOptions { json: None, md: None, filter: None, observe: false };

    fn verdict(opts: &SuiteOptions, rows: Vec<Row>) -> &'static str {
        Summary::new(Path::new("lists/x.txt"), opts, rows).verdict()
    }

    #[test]
    fn only_scored_passes_make_a_run_pass() {
        let scored = entry("a.nes", Category::Scored, Grader::Text);
        let info = entry("b.nes", Category::Info, Grader::Text);
        let variant = entry("c.nes", Category::Exclusive, Grader::Text);
        assert_eq!(verdict(&PLAIN, vec![row(&scored, Status::Pass, "1")]), "PASSED");
        for bad in [Status::Fail(1), Status::Undecided, Status::Timeout, Status::Jammed, Status::Error("x".into())] {
            assert_eq!(verdict(&PLAIN, vec![row(&scored, bad.clone(), "1")]), "FAILED", "{bad:?}");
        }
        // Nothing scored proves nothing, whatever the others say.
        assert_eq!(verdict(&PLAIN, vec![]), "FAILED");
        assert_eq!(verdict(&PLAIN, vec![row(&info, Status::Pass, "1"), row(&variant, Status::Pass, "2")]), "FAILED");
        // Observing is a choice, and says what it is.
        let observe = SuiteOptions { observe: true, ..PLAIN };
        assert_eq!(verdict(&observe, vec![row(&info, Status::Fail(1), "1")]), "NO SCORED TESTS");
        assert_eq!(verdict(&observe, vec![]), "FAILED");
        assert_eq!(verdict(&observe, vec![row(&scored, Status::Fail(1), "1")]), "FAILED");
    }

    #[test]
    fn an_observation_needs_a_rom_that_ran() {
        let scored = entry("a.nes", Category::Scored, Grader::Text);
        for category in [Category::Info, Category::Exclusive] {
            let other = entry("b.nes", category, Grader::Text);
            let run = |status| verdict(&PLAIN, vec![row(&scored, Status::Pass, "1"), row(&other, status, "2")]);
            assert_eq!(run(Status::Fail(2)), "PASSED");
            assert_eq!(run(Status::Undecided), "PASSED");
            assert_eq!(run(Status::Error("no such file".into())), "FAILED");
            assert_eq!(run(Status::Jammed), "FAILED");
        }
    }

    #[test]
    fn scenarios_files_contents_and_evidence_are_counted_apart() {
        let crc = |crc| Grader::FrameCrc { frames: vec![(60, crc)], ntsc: false };
        let entries = [
            entry("a.nes", Category::Scored, crc(1)),
            entry("a.nes", Category::Scored, crc(2)),
            entry("copy-of-a.nes", Category::Scored, Grader::Text),
            entry("b.nes", Category::Info, Grader::ApuMixer),
        ];
        let rows = vec![
            row(&entries[0], Status::Pass, "A"),
            row(&entries[1], Status::Fail(1), "A"),
            row(&entries[2], Status::Pass, "A"),
            row(&entries[3], Status::Fail(1), "B"),
        ];
        let summary = Summary::new(Path::new("lists/x.txt"), &PLAIN, rows);
        assert_eq!(summary.counts().describe(), "4 scenarios, 3 ROM files, 2 different ROMs");
        let kinds: Vec<_> = summary.by_evidence().into_iter().collect();
        assert_eq!(kinds, [(Evidence::Rom, (1, 1)), (Evidence::Recorded, (1, 2))]);
        let json = summary.json();
        for part in [
            "\"line\": 7,",
            "\"rom\": \"copy-of-a.nes\"",
            "\"distinct\": {\"scenarios\": 4, \"files\": 3, \"contents\": 2}",
            "\"passed\": 2,\n  \"scored\": 3,\n  \"total_roms\": 4",
            "\"verdict\": \"FAILED\"",
        ] {
            assert!(json.contains(part), "{part} in {json}");
        }
        let md = summary.markdown();
        assert!(md.contains("**FAILED**") && md.contains("## a \\| b") && md.contains("3 ROM files"), "{md}");
    }
}
