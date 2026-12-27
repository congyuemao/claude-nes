//! What becomes of the progress in several windows, crashes and failures.
//!
//! Some tests need windows that are processes of their own. They start this
//! test program again, asking only for [`window_process`], and tell it what to
//! do line by line. Nothing here depends on how fast anything runs.
//!
//! The battery RAM is filled with one number, its "progress". A file that
//! holds anything else is torn.

use crate::battery::SaveError;
use crate::files::{self, with_faults, Step};
use crate::game::{tests::battery_game, Game, SaveKind};
use crate::session::{OpenError, Session};
use nes_core::BatteryFit;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Set for processes that play the part of a window: the folder of the game.
const WINDOW: &str = "CLAUDE_NES_TEST_WINDOW";

fn play(game: &mut Game, progress: u64) {
    let len = game.nes.battery_ram().unwrap().len();
    let ram = progress.to_le_bytes().repeat(len / 8);
    assert_eq!(game.nes.load_battery_ram(&ram), BatteryFit::Exact);
}

fn progress_in(bytes: &[u8]) -> Option<u64> {
    let first: [u8; 8] = bytes.get(..8)?.try_into().unwrap();
    (bytes.len() == 0x2000 && bytes.chunks(8).all(|c| c == first)).then_some(u64::from_le_bytes(first))
}

fn progress_of(game: &Game) -> u64 {
    progress_in(game.nes.battery_ram().unwrap()).expect("torn RAM")
}

fn file(rom: &Path, suffix: &str) -> PathBuf {
    files::beside(rom, suffix)
}

/// A file that is not next to the game.
fn elsewhere(rom: &Path) -> PathBuf {
    rom.with_file_name("system-temp").join("elsewhere")
}

/// Write a complete save with `progress`, as an earlier session would have.
fn existing_save(rom: &Path, progress: u64) {
    fs::write(file(rom, ".sav"), progress.to_le_bytes().repeat(0x400)).unwrap();
}

/// The progress in every file next to the game, by the part of the name after
/// the game's. No file may be torn, empty or temporary.
fn saves(rom: &Path) -> BTreeMap<String, u64> {
    let game = rom.file_name().unwrap().to_str().unwrap();
    let names = fs::read_dir(rom.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    names
        .filter(|name| name != game && name != "system-temp")
        .map(|name| {
            let suffix = name.strip_prefix(game).unwrap_or_else(|| panic!("left behind: {name}")).to_owned();
            let bytes = fs::read(rom.with_file_name(&name)).unwrap();
            (suffix, progress_in(&bytes).unwrap_or_else(|| panic!("torn: {name}, {} bytes", bytes.len())))
        })
        .collect()
}

fn listed(entries: &[(&str, u64)]) -> BTreeMap<String, u64> {
    entries.iter().map(|&(name, progress)| (name.to_owned(), progress)).collect()
}

fn temporary_files(folder: &Path) -> usize {
    fs::read_dir(folder).unwrap().filter(|e| e.as_ref().unwrap().path().extension() == Some("tmp".as_ref())).count()
}

fn remove(rom: &Path) {
    fs::remove_dir_all(rom.parent().unwrap()).unwrap();
}

fn open(rom: &Path) -> Session {
    let mut session = Session::new(None, None);
    session.load(rom, false).unwrap();
    session
}

fn game(session: &mut Session) -> &mut Game {
    session.game.as_mut().unwrap()
}

// ------------------------------------------------------------- real processes

/// A window in a process of its own. Killed when dropped.
struct Window {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Window {
    fn open(rom: &Path) -> Self {
        Self::open_with_temp(rom, "system-temp")
    }

    /// `temp`: the folder it takes for the system's, where the lock is.
    fn open_with_temp(rom: &Path, temp: &str) -> Self {
        let temp = rom.with_file_name(temp);
        fs::create_dir_all(&temp).unwrap();
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "window_tests::window_process", "--nocapture"])
            .env(WINDOW, rom)
            .envs(["TMP", "TEMP", "TMPDIR"].map(|name| (name, &temp)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        let mut window = Self { process, input, output };
        assert_eq!(window.reply(), "open");
        window
    }

    fn tell(&mut self, command: &str) {
        writeln!(self.input, "{command}").unwrap();
    }

    fn reply(&mut self) -> String {
        let mut line = String::new();
        while self.output.read_line(&mut line).unwrap() > 0 {
            // The test program prints lines of its own, and no line ends.
            if let Some((_, reply)) = line.trim_end().split_once("window: ") {
                return reply.to_owned();
            }
            line.clear();
        }
        panic!("the window is gone");
    }

    fn ask(&mut self, command: &str) -> String {
        self.tell(command);
        self.reply()
    }

    /// End the process as the system would, wherever it is.
    fn kill(mut self) {
        self.process.kill().unwrap();
        self.process.wait().unwrap();
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// Not a test of its own: the other side of [`Window`].
#[test]
fn window_process() {
    let Some(rom) = std::env::var_os(WINDOW).map(PathBuf::from) else { return };
    let mut session = open(&rom);
    let answer = |text: &str| {
        println!("window: {text}");
        io::stdout().flush().unwrap();
    };
    let read = || {
        let mut line = String::new();
        if io::stdin().read_line(&mut line).unwrap() == 0 {
            std::process::exit(0); // The test failed and left.
        }
        line.trim_end().to_owned()
    };
    let report = |session: &mut Session, result: Result<(), String>| match (result, session.messages.pop()) {
        (Ok(()), None) => "quiet".to_owned(),
        (Ok(()), Some(message)) => message.title.to_owned(),
        (Err(e), _) => format!("failed: {e}"),
    };
    answer("open");
    loop {
        let line = read();
        let mut words = line.split(' ');
        let command = words.next().unwrap();
        let number = words.next().map_or(0, |word| word.parse::<u64>().unwrap());
        match command {
            "play" => {
                play(game(&mut session), number);
                answer("played");
            }
            "autosave" => {
                session.autosave();
                answer(&report(&mut session, Ok(())));
            }
            "quit" => {
                let result = session.put_away();
                answer(&report(&mut session, result));
                return;
            }
            // Stop when a new file is written, or about to get its name.
            "autosave-until-written" | "autosave-until-rename" => {
                let rename = command.ends_with("rename");
                let stop = move |step: Step| {
                    if matches!(step, Step::Rename) == rename {
                        answer("stopped");
                        read();
                    }
                    Ok(())
                };
                with_faults(stop, || session.autosave());
                answer(&report(&mut session, Ok(())));
            }
            // Save `number` times without looking left or right.
            "keep-saving" => {
                let id = progress_of(game(&mut session));
                for round in 1..=number {
                    play(game(&mut session), id + round);
                    session.autosave();
                }
                let result = session.put_away();
                answer(&report(&mut session, result));
            }
            // Open the game, play on from what is there and save, again and
            // again. Report what each save came from and where it went.
            "keep-opening" => {
                let id = progress_of(game(&mut session));
                session.game = None;
                let mut log = Vec::new();
                for round in 1..=number {
                    session.load(&rom, false).unwrap();
                    let from = progress_of(game(&mut session));
                    play(game(&mut session), id + round);
                    session.put_away().unwrap();
                    let place = if session.messages.pop().is_some() { "copy" } else { "main" };
                    log.push(format!("{from}>{}>{place}", id + round));
                }
                answer(&log.join(","));
            }
            // Open the game, play on and import a save, again and again.
            // Report the progress that every import promised to keep.
            "keep-importing" => {
                let id = progress_of(game(&mut session));
                session.game = None;
                let import = elsewhere(&rom).with_added_extension(id.to_string());
                let mut log = Vec::new();
                for round in 1..=number {
                    session.load(&rom, false).unwrap();
                    play(game(&mut session), id + round);
                    fs::write(&import, (id + 5000 + round).to_le_bytes().repeat(0x400)).unwrap();
                    if session.import(&import, SaveKind::Battery).is_ok() {
                        log.push((id + round).to_string());
                    }
                }
                answer(&log.join(","));
            }
            _ => panic!("{line}"),
        }
    }
}

const MOVED: &str = "Saved to another file (已存到另一个文件)";
const NOT_YET: &str = "Not saved yet (还没能存档)";

#[test]
fn two_windows_keep_both_games_in_any_order() {
    for existing in [false, true] {
        for second_quits_first in [false, true] {
            for autosave in [false, true] {
                let rom = battery_game("two-windows");
                if existing {
                    existing_save(&rom, 100);
                }
                let mut a = Window::open(&rom);
                let mut b = Window::open(&rom);
                a.ask("play 1");
                b.ask("play 2");
                if autosave {
                    assert_eq!(a.ask("autosave"), "quiet");
                    assert_eq!(saves(&rom), listed(&[(".sav", 1)]));
                    assert_eq!(b.ask("autosave"), MOVED);
                    assert_eq!(saves(&rom), listed(&[(".sav", 1), (" (copy 1).sav", 2)]));
                    a.ask("play 3");
                    b.ask("play 4");
                    assert_eq!(b.ask("autosave"), "quiet");
                    a.ask("play 5");
                }
                let (first, second) = if second_quits_first { (&mut b, &mut a) } else { (&mut a, &mut b) };
                let results = [first.ask("quit"), second.ask("quit")];
                let expected = match (autosave, second_quits_first) {
                    // The first to save gets the usual file.
                    (true, _) => listed(&[(".sav", 5), (" (copy 1).sav", 4)]),
                    (false, false) => listed(&[(".sav", 1), (" (copy 1).sav", 2)]),
                    (false, true) => listed(&[(".sav", 2), (" (copy 1).sav", 1)]),
                };
                assert_eq!(saves(&rom), expected);
                assert_eq!(results, if autosave { ["quiet", "quiet"] } else { ["quiet", MOVED] });
                remove(&rom);
            }
        }
    }
}

#[test]
fn a_window_that_did_nothing_changes_nothing() {
    let rom = battery_game("idle-window");
    existing_save(&rom, 100);
    let mut idle = Window::open(&rom);
    let mut busy = Window::open(&rom);
    busy.ask("play 1");
    assert_eq!(busy.ask("quit"), "quiet");
    assert_eq!(idle.ask("autosave"), "quiet");
    assert_eq!(idle.ask("quit"), "quiet");
    assert_eq!(saves(&rom), listed(&[(".sav", 1)]));
    remove(&rom);
}

#[test]
fn many_windows_saving_at_once_lose_nothing() {
    let rom = battery_game("saving-at-once");
    let ids = [10_000, 20_000, 30_000, 40_000];
    let mut windows = ids.map(|_| Window::open(&rom));
    for (window, id) in windows.iter_mut().zip(ids) {
        window.ask(&format!("play {id}"));
    }
    windows.iter_mut().for_each(|window| window.tell("keep-saving 40"));
    for window in &mut windows {
        window.reply();
    }
    let found = saves(&rom);
    for id in ids {
        assert!(found.values().any(|&progress| progress == id + 40), "{id} is missing from {found:?}");
    }
    remove(&rom);
}

#[test]
fn many_windows_opening_and_saving_never_replace_what_they_did_not_see() {
    let rom = battery_game("opening-at-once");
    existing_save(&rom, 1);
    let ids = [10_000, 20_000, 30_000, 40_000];
    let mut windows = ids.map(|_| Window::open(&rom));
    for (window, id) in windows.iter_mut().zip(ids) {
        window.ask(&format!("play {id}"));
    }
    windows.iter_mut().for_each(|window| window.tell("keep-opening 40"));
    let log: Vec<String> =
        windows.iter_mut().flat_map(|window| window.reply().split(',').map(str::to_owned).collect::<Vec<_>>()).collect();
    assert_eq!(log.len(), ids.len() * 40);
    let mut found = saves(&rom);
    let last = found.remove(".sav").unwrap();
    // Follow the usual file from the first save to the last one. If a window
    // had replaced something it never saw, two saves would come from one.
    let mut next = BTreeMap::new();
    let mut copies = Vec::new();
    for entry in &log {
        let [from, to, place] = entry.split('>').collect::<Vec<_>>().try_into().unwrap();
        let (from, to) = (from.parse::<u64>().unwrap(), to.parse::<u64>().unwrap());
        if place == "main" {
            assert_eq!(next.insert(from, to), None, "two saves replaced {from}");
        } else {
            copies.push(to);
        }
    }
    let (mut at, mut steps) = (1, 0);
    while let Some(&to) = next.get(&at) {
        (at, steps) = (to, steps + 1);
    }
    assert_eq!((at, steps), (last, next.len()));
    let mut kept: Vec<u64> = found.into_values().collect();
    kept.sort();
    copies.sort();
    assert_eq!(kept, copies);
    remove(&rom);
}

#[test]
fn many_windows_importing_at_once_keep_every_backup() {
    let rom = battery_game("importing-at-once");
    let ids = [10_000, 20_000, 30_000];
    let mut windows = ids.map(|_| Window::open(&rom));
    for (window, id) in windows.iter_mut().zip(ids) {
        window.ask(&format!("play {id}"));
    }
    windows.iter_mut().for_each(|window| window.tell("keep-importing 10"));
    let replies = windows.each_mut().map(Window::reply);
    let found: Vec<u64> = saves(&rom).into_values().collect();
    let promised: Vec<u64> = replies.iter().flat_map(|log| log.split(',')).map(|p| p.parse().unwrap()).collect();
    assert!(!promised.is_empty());
    for progress in promised {
        assert!(found.contains(&progress), "{progress} is missing from {found:?}");
    }
    remove(&rom);
}

#[test]
fn a_window_waits_for_its_turn_and_gives_up_in_time() {
    let rom = battery_game("turns");
    existing_save(&rom, 100);
    let mut a = Window::open(&rom);
    let mut b = Window::open(&rom);
    let mut c = Window::open(&rom);
    a.ask("play 1");
    b.ask("play 2");
    c.ask("play 3");
    // `a` has looked at the file and is about to replace it.
    assert_eq!(a.ask("autosave-until-rename"), "stopped");
    assert_eq!(b.ask("autosave"), NOT_YET);
    assert_eq!(b.ask("autosave"), "quiet", "once is enough");
    assert_eq!(fs::read(file(&rom, ".sav")).unwrap()[0], 100);
    // Leaving does not wait forever, and does not lose anything either.
    assert_eq!(c.ask("quit"), MOVED);
    assert_eq!(a.ask("go on"), "quiet");
    assert_eq!(b.ask("autosave"), MOVED);
    assert_eq!(a.ask("quit"), "quiet");
    assert_eq!(b.ask("quit"), "quiet");
    assert_eq!(saves(&rom), listed(&[(".sav", 1), (" (copy 1).sav", 3), (" (copy 2).sav", 2)]));
    remove(&rom);
}

#[test]
fn a_killed_window_leaves_the_old_save_and_no_files() {
    for stop in ["autosave-until-written", "autosave-until-rename"] {
        let rom = battery_game("killed");
        let folder = rom.parent().unwrap();
        existing_save(&rom, 100);
        let mut a = Window::open(&rom);
        a.ask("play 1");
        assert_eq!(a.ask(stop), "stopped");
        assert_eq!(temporary_files(folder), 1);
        if stop == "autosave-until-written" {
            // A window that does not share the lock (another user's, or on
            // another computer) must not delete the file while it is written.
            drop(Window::open_with_temp(&rom, "system-temp/other"));
            assert_eq!(temporary_files(folder), 1);
        }
        a.kill();
        assert_eq!(temporary_files(folder), 1);
        let mut b = Window::open(&rom);
        assert_eq!(saves(&rom), listed(&[(".sav", 100)]));
        b.ask("play 2");
        assert_eq!(b.ask("quit"), "quiet");
        assert_eq!(saves(&rom), listed(&[(".sav", 2)]));
        remove(&rom);
    }
}

// --------------------------------------------------- failures at every step

fn write_state(rom: &Path, slot: u8, progress: u64) {
    let mut game = Game::load(rom).unwrap();
    play(&mut game, progress);
    fs::write(file(rom, &format!(".state{slot}")), game.nes.save_state()).unwrap();
}

/// A session that writes every kind of file. Returns the progress that has to
/// be found somewhere afterwards. `check` is told about every result.
fn eventful_session(rom: &Path, mut check: impl FnMut(&mut Session, Result<(), String>)) -> Vec<u64> {
    let mut a = open(rom);
    let mut b = open(rom);
    play(game(&mut a), 1);
    a.autosave();
    check(&mut a, Ok(()));
    // Another window's progress is in the way.
    play(game(&mut b), 2);
    b.autosave();
    check(&mut b, Ok(()));
    // The state in slot 1 has 50 in its battery RAM.
    let loaded = game(&mut a).load_state(1);
    check(&mut a, loaded);
    let kept = game(&mut a).save_state(2);
    check(&mut a, kept);
    a.autosave();
    check(&mut a, Ok(()));
    play(game(&mut a), 3);
    let import = elsewhere(rom);
    fs::write(&import, 4u64.to_le_bytes().repeat(0x400)).unwrap();
    let imported = a.import(&import, SaveKind::Battery).map(|_| ());
    let done = imported.is_ok();
    check(&mut a, imported);
    let result = a.put_away();
    check(&mut a, result);
    let result = b.put_away();
    check(&mut b, result);
    let mut progress = vec![1, 2, 3];
    progress.extend(done.then_some(4));
    progress
}

fn eventful_game(test: &str) -> PathBuf {
    let rom = battery_game(test);
    // A longer file from another emulator: it has to end up in a backup.
    fs::write(file(&rom, ".sav"), 100u64.to_le_bytes().repeat(0x800)).unwrap();
    write_state(&rom, 1, 50);
    fs::write(file(&rom, ".state2"), b"an old state").unwrap();
    rom
}

/// Everything next to the game after [`eventful_session`], and that nothing is
/// torn, left behind or missing.
fn check_everything_is_there(rom: &Path, progress: &[u64], what: &str) {
    let mut found = Vec::new();
    for entry in fs::read_dir(rom.parent().unwrap()).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        let bytes = || fs::read(rom.with_file_name(&name)).unwrap();
        if name.ends_with(".sav") || name.contains(".sav.bak") {
            let bytes = bytes();
            let small = &bytes[..bytes.len().min(0x2000)];
            let progress = progress_in(small).unwrap_or_else(|| panic!("{what}: torn: {name}, {} bytes", bytes.len()));
            assert!(bytes.len() == 0x2000 || (progress, bytes.len()) == (100, 0x4000), "{what}: {name}");
            found.push(progress);
        } else if name.contains(".state") {
            let bytes = bytes();
            let mut game = Game::load(rom).unwrap();
            assert!(bytes == b"an old state" || game.nes.load_state(&bytes).is_ok(), "{what}: torn: {name}");
        } else {
            assert!(name == "test.nes" || name == "system-temp", "{what}: left behind: {name}");
        }
    }
    for progress in progress.iter().chain(&[100]) {
        assert!(found.contains(progress), "{what}: {progress} is missing, found {found:?}");
    }
}

/// Let step number `at` go wrong with `fault`, and count the steps.
fn fail_at(at: usize, fault: impl Fn(Step) -> io::Result<()> + 'static) -> impl FnMut(Step) -> io::Result<()> {
    let mut count = 0;
    move |step| {
        if matches!(step, Step::Busy) {
            return Ok(());
        }
        count += 1;
        if count == at {
            fault(step)
        } else {
            Ok(())
        }
    }
}

/// Half of the file is on the disk, then the disk is full. Or the new file
/// does not get its name.
fn break_step(step: Step) -> io::Result<()> {
    match step {
        Step::Written(file) => {
            file.set_len(file.metadata()?.len() / 2)?;
            Err(ErrorKind::StorageFull.into())
        }
        Step::Rename => Err(ErrorKind::PermissionDenied.into()),
        Step::Busy => Ok(()),
    }
}

/// Run an [`eventful_session`] on a new game for every step it has, letting
/// that step fail. Returns the number of steps.
fn steps_in(test: &str) -> usize {
    let rom = eventful_game(test);
    let steps = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = steps.clone();
    let count = move |step: Step| {
        counter.set(counter.get() + usize::from(!matches!(step, Step::Busy)));
        Ok(())
    };
    let progress = with_faults(count, || {
        eventful_session(&rom, |session, result| {
            result.unwrap();
            assert!(session.messages.iter().all(|m| m.title == MOVED), "{:?}", session.messages);
        })
    });
    check_everything_is_there(&rom, &progress, "no fault");
    remove(&rom);
    steps.get()
}

#[test]
fn nothing_is_lost_when_any_one_step_fails() {
    let steps = steps_in("count-steps");
    assert!(steps >= 20, "{steps}");
    for at in 1..=steps {
        let rom = eventful_game("one-fault");
        let mut told = 0;
        let progress = with_faults(fail_at(at, break_step), || {
            eventful_session(&rom, |session, result| {
                told += usize::from(result.is_err());
                told += session.messages.drain(..).filter(|m| m.title == NOT_YET).count();
            })
        });
        check_everything_is_there(&rom, &progress, &format!("step {at}"));
        // Less often is fine: the progress may be safe in a copy after all.
        assert!(told <= 1, "step {at}: told {told} times");
        remove(&rom);
    }
}

#[test]
fn nothing_saved_is_lost_when_the_player_dies_at_any_step() {
    // The process ends without cleaning up, as if killed at that step.
    const AT: &str = "CLAUDE_NES_TEST_DIE_AT";
    if let (Some(rom), Some(at)) = (std::env::var_os(WINDOW), std::env::var_os(AT)) {
        let at = at.to_str().unwrap().parse().unwrap();
        let mut log = fs::File::create(elsewhere(Path::new(&rom)).with_extension("log")).unwrap();
        with_faults(fail_at(at, |_| std::process::exit(9)), || {
            eventful_session(Path::new(&rom), |_, _| writeln!(log).unwrap());
        });
        std::process::exit(0);
    }
    let steps = steps_in("count-deaths");
    let start = |at: usize| {
        let rom = eventful_game(&format!("death-{at}"));
        let process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "window_tests::nothing_saved_is_lost_when_the_player_dies_at_any_step"])
            .env(WINDOW, &rom)
            .env(AT, at.to_string())
            .envs(["TMP", "TEMP", "TMPDIR"].map(|name| (name, rom.with_file_name("system-temp"))))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        (at, rom, process)
    };
    // A few at a time: starting programs is slow on some systems.
    for some in (1..=steps).collect::<Vec<_>>().chunks(4) {
        for (at, rom, mut process) in some.iter().copied().map(start).collect::<Vec<_>>() {
            assert_eq!(process.wait().unwrap().code(), Some(9), "step {at}");
            // The other processes have locks of their own.
            files::set_lock_folder(rom.with_file_name("system-temp"));
            let results = fs::read(elsewhere(&rom).with_extension("log")).unwrap().len();
            // An empty file may remain that had only just reserved its name.
            for entry in fs::read_dir(rom.parent().unwrap()).unwrap() {
                let entry = entry.unwrap();
                if entry.path().is_file() && entry.metadata().unwrap().len() == 0 {
                    fs::remove_file(entry.path()).unwrap();
                }
            }
            let mut session = open(&rom);
            // What each of its results up to then had promised.
            let safe = [&[][..], &[1], &[1, 2], &[1, 2], &[1, 2], &[1, 2], &[1, 2, 3, 4]][results.min(6)];
            check_everything_is_there(&rom, safe, &format!("death at step {at}"));
            play(game(&mut session), 7);
            session.put_away().unwrap();
            check_everything_is_there(&rom, &[7], &format!("after death at step {at}"));
            remove(&rom);
        }
    }
}

#[test]
fn a_failing_autosave_is_reported_once_until_it_works_again() {
    let rom = battery_game("report-once");
    let mut session = open(&rom);
    play(game(&mut session), 1);
    let full = |_: Step| Err(ErrorKind::StorageFull.into());
    let mut autosave = |fault: bool| {
        if fault {
            with_faults(full, || session.autosave());
        } else {
            session.autosave();
        }
        let titles: Vec<_> = session.messages.drain(..).map(|m| m.title).collect();
        // Every save has something to write.
        let next = progress_of(game(&mut session)) + 1;
        play(game(&mut session), next);
        titles
    };
    assert_eq!(autosave(true), [NOT_YET]);
    for _ in 0..3 {
        assert!(autosave(true).is_empty());
    }
    assert!(saves(&rom).is_empty());
    assert!(autosave(false).is_empty());
    assert_eq!(saves(&rom), listed(&[(".sav", 5)]));
    assert_eq!(autosave(true), [NOT_YET]);
    // Another game has not been reported yet.
    session.load(&rom, false).unwrap();
    play(game(&mut session), 9);
    with_faults(full, || session.autosave());
    assert_eq!(session.messages.len(), 1);
    remove(&rom);
}

#[test]
fn a_game_that_cannot_be_saved_stays_until_the_player_gives_it_up() {
    let rom = battery_game("cannot-save");
    let other = elsewhere(&rom);
    fs::copy(&rom, &other).unwrap();
    let mut session = open(&rom);
    play(game(&mut session), 1);
    let full = |_: Step| Err(ErrorKind::StorageFull.into());
    with_faults(full, || {
        assert!(session.put_away().is_err());
        assert!(matches!(session.load(&other, false), Err(OpenError::Unsaved(_))));
        assert_eq!(progress_of(game(&mut session)), 1);
        session.load(&other, true).unwrap();
        assert_eq!(game(&mut session).name, "elsewhere");
    });
    assert!(saves(&rom).is_empty());
    remove(&rom);
}

// ------------------------------------------------------ files that get in the way

#[test]
fn a_save_file_that_cannot_be_replaced_leads_to_a_copy() {
    let rom = battery_game("blocked");
    let mut session = open(&rom);
    play(game(&mut session), 1);
    let blocker = file(&rom, ".sav");
    fs::create_dir(&blocker).unwrap();
    session.autosave();
    assert_eq!(session.messages.pop().unwrap().title, NOT_YET);
    session.put_away().unwrap();
    let message = session.messages.pop().unwrap();
    assert_eq!(message.title, MOVED);
    assert!(message.text.contains("test.nes (copy 1).sav"), "{}", message.text);
    // The window goes on in the copy.
    play(game(&mut session), 2);
    session.put_away().unwrap();
    assert!(session.messages.is_empty());
    // A game is not opened without its save if the save is only unreadable.
    let error = session.load(&rom, false).unwrap_err();
    assert!(matches!(&error, OpenError::Game(e) if e.contains("folder")), "{error:?}");
    assert_eq!(progress_of(game(&mut session)), 2);
    fs::remove_dir(&blocker).unwrap();
    assert_eq!(saves(&rom), listed(&[(" (copy 1).sav", 2)]));
    remove(&rom);
}

#[cfg(windows)]
#[test]
fn a_read_only_save_file_stays() {
    let rom = battery_game("read-only-file");
    existing_save(&rom, 100);
    let save = file(&rom, ".sav");
    let writable = fs::metadata(&save).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    fs::set_permissions(&save, read_only).unwrap();
    let mut session = open(&rom);
    play(game(&mut session), 1);
    session.autosave();
    assert_eq!(session.messages.pop().unwrap().title, NOT_YET);
    session.put_away().unwrap();
    assert_eq!(session.messages.pop().unwrap().title, MOVED);
    assert_eq!(saves(&rom), listed(&[(".sav", 100), (" (copy 1).sav", 1)]));
    fs::set_permissions(&save, writable).unwrap();
    remove(&rom);
}

#[cfg(unix)]
#[test]
fn progress_from_a_read_only_folder_goes_to_the_spare_folder() {
    use std::os::unix::fs::PermissionsExt;
    let rom = battery_game("read-only-folder");
    let spare = battery_game("read-only-folder-spare");
    existing_save(&rom, 100);
    let folder = rom.parent().unwrap();
    fs::set_permissions(folder, fs::Permissions::from_mode(0o555)).unwrap();
    // The superuser may write everywhere.
    if fs::write(folder.join("probe"), "").is_err() {
        let mut session = Session::new(None, Some(spare.parent().unwrap().to_owned()));
        session.load(&rom, false).unwrap();
        play(game(&mut session), 1);
        session.autosave();
        assert_eq!(session.messages.pop().unwrap().title, NOT_YET);
        session.put_away().unwrap();
        assert_eq!(session.messages.pop().unwrap().title, MOVED);
        assert_eq!(saves(&spare), listed(&[(" (copy 1).sav", 1)]));
        assert_eq!(saves(&rom), listed(&[(".sav", 100)]));
    }
    fs::set_permissions(folder, fs::Permissions::from_mode(0o755)).unwrap();
    remove(&rom);
    remove(&spare);
}

#[test]
fn progress_survives_a_folder_that_is_gone() {
    // As if the game were on a drive that has been unplugged.
    let rom = battery_game("unplugged");
    let spare = battery_game("unplugged-spare");
    let mut session = Session::new(None, Some(spare.parent().unwrap().to_owned()));
    session.load(&rom, false).unwrap();
    play(game(&mut session), 1);
    remove(&rom);
    session.autosave();
    assert_eq!(session.messages.pop().unwrap().title, NOT_YET);
    session.put_away().unwrap();
    assert_eq!(session.messages.pop().unwrap().title, MOVED);
    assert_eq!(saves(&spare), listed(&[(" (copy 1).sav", 1)]));
    remove(&spare);
}

#[test]
fn leftovers_with_this_process_id_do_not_stop_a_save() {
    let rom = battery_game("same-id");
    let mut session = open(&rom);
    let ours = |number| rom.with_file_name(format!("claude-nes-{}-{number}.tmp", std::process::id()));
    let others = ["claude-nes-1.tmp", "claude-nes--1.tmp", "claude-nes-1-1.tmp.txt", "my claude-nes-1-1.tmp"];
    for name in others {
        fs::write(rom.with_file_name(name), "not ours").unwrap();
    }
    for number in 0..3 {
        fs::write(ours(number), "half").unwrap();
    }
    play(game(&mut session), 1);
    session.autosave();
    assert!(session.messages.is_empty(), "{:?}", session.messages);
    assert_eq!(fs::read(file(&rom, ".sav")).unwrap()[0], 1);
    assert_eq!(temporary_files(rom.parent().unwrap()), 3 + 3);
    session.load(&rom, false).unwrap();
    assert_eq!(temporary_files(rom.parent().unwrap()), 3);
    for name in others {
        assert_eq!(fs::read(rom.with_file_name(name)).unwrap(), b"not ours");
    }
    remove(&rom);
}

#[test]
fn a_long_name_does_not_cost_progress() {
    // Names can have 255 bytes or, on Windows and macOS, 255 characters. The
    // .sav has room next to some of these games and not next to others.
    for (letter, len) in [("a", 236), ("a", 247), ("a", 249), ("存", 80), ("存", 83)] {
        let short = battery_game("long-name");
        let rom = short.with_file_name(format!("{}.nes", letter.repeat(len)));
        fs::rename(&short, &rom).unwrap();
        let mut session = open(&rom);
        play(game(&mut session), 1);
        session.autosave();
        if (len + 8) * letter.len() <= 255 {
            assert!(session.messages.is_empty(), "{:?}", session.messages);
            let mut other = open(&rom);
            fs::write(Path::new(&file(&rom, ".sav")), 3u64.to_le_bytes().repeat(0x400)).ok();
            play(game(&mut other), 2);
            other.autosave();
        }
        play(game(&mut session), 4);
        session.put_away().unwrap();
        let found: Vec<_> = fs::read_dir(rom.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|path| SaveKind::from_path(path) == Some(SaveKind::Battery))
            .map(|path| progress_in(&fs::read(path).unwrap()).unwrap())
            .collect();
        assert!(found.contains(&4), "{len}: {found:?}");
        assert_eq!(temporary_files(rom.parent().unwrap()), 0);
        remove(&rom);
    }
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn a_name_that_is_not_unicode_works() {
    #[cfg(windows)]
    let name = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&[0xd800, 0x2e, 0x6e, 0x65, 0x73]);
    #[cfg(unix)]
    let name = <std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(b"\xff.nes".to_vec());
    let rom = battery_game("not-unicode").with_file_name(name);
    fs::rename(rom.with_file_name("test.nes"), &rom).unwrap();
    let (mut a, mut b) = (open(&rom), open(&rom));
    play(game(&mut a), 1);
    play(game(&mut b), 2);
    a.put_away().unwrap();
    b.put_away().unwrap();
    assert_eq!(progress_of(game(&mut open(&rom))), 1);
    assert_eq!(progress_in(&fs::read(file(&rom, " (copy 1).sav")).unwrap()), Some(2));
    remove(&rom);
}

#[test]
fn other_paths_to_the_same_game_are_the_same_game() {
    let rom = battery_game("other-paths");
    let folder = rom.parent().unwrap();
    let dotted = folder.join(".").join("..").join(folder.file_name().unwrap()).join("test.nes");
    let mut paths = vec![dotted];
    // Upper and lower case, where the file system does not care.
    paths.extend(Some(rom.with_file_name("TEST.NES")).filter(|path| path.exists()));
    // Links need special rights on Windows.
    let link = folder.with_added_extension("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(folder, &link).unwrap();
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(folder, &link);
    paths.extend(Some(link.join("test.nes")).filter(|path| path.exists()));
    for path in paths {
        let (mut a, mut b) = (open(&rom), open(&path));
        play(game(&mut a), 1);
        play(game(&mut b), 2);
        a.put_away().unwrap();
        b.put_away().unwrap();
        let found: Vec<u64> = fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| SaveKind::from_path(p).is_some())
            .map(|p| progress_in(&fs::read(&p).unwrap()).unwrap())
            .collect();
        assert!(found.len() == 2 && found.contains(&1) && found.contains(&2), "{}: {found:?}", path.display());
        for entry in fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
            if SaveKind::from_path(&entry).is_some() {
                fs::remove_file(entry).unwrap();
            }
        }
    }
    #[cfg(unix)]
    fs::remove_file(&link).unwrap();
    #[cfg(windows)]
    let _ = fs::remove_dir(&link);
    remove(&rom);
}

#[test]
fn a_save_file_that_is_a_link_stays_one() {
    let rom = battery_game("linked-save");
    let elsewhere = battery_game("linked-save-target");
    existing_save(&elsewhere, 100);
    let (link, target) = (file(&rom, ".sav"), file(&elsewhere, ".sav"));
    #[cfg(unix)]
    std::os::unix::fs::symlink(&target, &link).unwrap();
    #[cfg(windows)]
    if std::os::windows::fs::symlink_file(&target, &link).is_err() {
        println!("not checked: this user may not make links");
        remove(&rom);
        remove(&elsewhere);
        return;
    }
    let mut session = open(&rom);
    assert_eq!(progress_of(game(&mut session)), 100);
    play(game(&mut session), 1);
    session.put_away().unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(saves(&elsewhere), listed(&[(".sav", 1)]));
    assert_eq!(saves(&rom), listed(&[(".sav", 1)]));
    remove(&rom);
    remove(&elsewhere);
}

// ---------------------------------------------------- imports, states and games

#[test]
fn an_import_in_a_window_with_a_copy_keeps_every_side() {
    let rom = battery_game("import-conflict");
    let (mut a, mut b) = (open(&rom), open(&rom));
    play(game(&mut a), 1);
    a.autosave();
    play(game(&mut b), 2);
    b.autosave();
    assert_eq!(b.messages.pop().unwrap().title, MOVED);
    play(game(&mut b), 3);
    // Dropping the copy on its own window makes it the game's save.
    b.import(&file(&rom, " (copy 1).sav"), SaveKind::Battery).unwrap();
    assert!(b.messages.is_empty());
    assert_eq!(progress_of(game(&mut b)), 2);
    assert_eq!(saves(&rom), listed(&[(".sav", 2), (".sav.bak", 1), (" (copy 1).sav", 3)]));
    // It continues there, and the other window now has the copy.
    play(game(&mut b), 4);
    b.autosave();
    play(game(&mut a), 5);
    a.autosave();
    assert_eq!(a.messages.pop().unwrap().title, MOVED);
    let expected = [(".sav", 4), (".sav.bak", 1), (" (copy 1).sav", 3), (" (copy 2).sav", 5)];
    assert_eq!(saves(&rom), listed(&expected));
    remove(&rom);
}

#[test]
fn an_import_that_meets_another_windows_save_keeps_every_side() {
    let rom = battery_game("import-first-conflict");
    let (mut a, mut b) = (open(&rom), open(&rom));
    let import = elsewhere(&rom);
    fs::write(&import, 9u64.to_le_bytes().repeat(0x400)).unwrap();
    play(game(&mut a), 1);
    a.autosave();
    play(game(&mut b), 2);
    b.import(&import, SaveKind::Battery).unwrap();
    assert_eq!(b.messages.pop().unwrap().title, MOVED);
    assert_eq!(saves(&rom), listed(&[(".sav", 9), (".sav.bak", 1), (" (copy 1).sav", 2)]));
    remove(&rom);
}

#[test]
fn a_failed_import_changes_nothing_in_the_game() {
    let rom = battery_game("import-fails");
    existing_save(&rom, 100);
    let mut session = open(&rom);
    let import = elsewhere(&rom);
    fs::write(&import, 9u64.to_le_bytes().repeat(0x400)).unwrap();
    let full = |_: Step| Err(ErrorKind::StorageFull.into());
    with_faults(full, || session.import(&import, SaveKind::Battery).unwrap_err());
    assert_eq!(progress_of(game(&mut session)), 100);
    assert_eq!(saves(&rom), listed(&[(".sav", 100)]));
    // The progress moves to a copy, and only then something goes wrong: the
    // player hears of both. (A new file is one step, and its name another.)
    existing_save(&rom, 101);
    play(game(&mut session), 1);
    let error = with_faults(fail_at(3, break_step), || session.import(&import, SaveKind::Battery).unwrap_err());
    assert!(error.contains("(copy 1).sav") && error.contains(".sav.bak: "), "{error}");
    assert_eq!(progress_of(game(&mut session)), 1);
    assert_eq!(saves(&rom), listed(&[(".sav", 101), (" (copy 1).sav", 1)]));
    remove(&rom);
}

#[test]
fn backups_with_the_same_name_do_not_replace_each_other() {
    // Another program creates the next free name at the last moment.
    let rom = battery_game("backup-race");
    fs::write(file(&rom, ".sav"), 100u64.to_le_bytes().repeat(0x800)).unwrap();
    let mut session = open(&rom);
    play(game(&mut session), 1);
    let backup = file(&rom, ".sav.bak");
    let other = backup.clone();
    let meanwhile = move |step: Step| {
        if matches!(step, Step::Written(_)) && !other.exists() {
            fs::write(&other, 77u64.to_le_bytes().repeat(0x400)).unwrap();
        }
        Ok(())
    };
    with_faults(meanwhile, || session.autosave());
    assert!(session.messages.is_empty(), "{:?}", session.messages);
    assert_eq!(progress_in(&fs::read(&backup).unwrap()), Some(77));
    assert_eq!(fs::read(file(&rom, ".sav.bak2")).unwrap().len(), 0x4000);
    assert_eq!(fs::read(file(&rom, ".sav")).unwrap()[0], 1);
    remove(&rom);
}

#[test]
fn saves_replaced_by_states_are_kept() {
    let rom = battery_game("replaced");
    let state = elsewhere(&rom);
    let mut other = open(&rom);
    play(game(&mut other), 50);
    fs::write(&state, game(&mut other).nes.save_state()).unwrap();
    drop(other);

    let mut session = open(&rom);
    let minutes = |session: &mut Session, minutes: u64| game(session).nes.ppu.frame_count += minutes * 60 * 60;
    let load = |session: &mut Session| {
        session.import(&state, SaveKind::State).unwrap();
        assert_eq!(progress_of(game(session)), 50);
    };
    // A game that never saved has nothing to keep.
    load(&mut session);
    session.autosave();
    assert_eq!(saves(&rom), listed(&[(".sav", 50)]));
    // The older progress that was in the state goes into the usual file, and
    // the newer one, which has not even been written yet, next to it.
    minutes(&mut session, 90);
    play(game(&mut session), 1);
    load(&mut session);
    session.autosave();
    let expected = |replaced: &[u64]| {
        let names: Vec<_> = (1..=replaced.len()).map(|n| format!(" (replaced {n}).sav")).collect();
        let mut files = listed(&[(".sav", 50)]);
        files.extend(names.into_iter().zip(replaced.iter().copied()));
        files
    };
    assert_eq!(saves(&rom), expected(&[1]));
    // Loading the same state again replaces nothing.
    load(&mut session);
    session.autosave();
    assert_eq!(saves(&rom), expected(&[1]));
    // Quick retries share one file, however many there are.
    for retry in 10..30 {
        minutes(&mut session, 1);
        play(game(&mut session), retry);
        session.autosave();
        load(&mut session);
        session.autosave();
        assert_eq!(saves(&rom), expected(&[retry, 1]));
    }
    // After a longer time of play each is kept, up to five.
    for longer in 2..=4 {
        minutes(&mut session, 5);
        play(game(&mut session), longer);
        load(&mut session);
        session.put_away().unwrap();
    }
    assert_eq!(saves(&rom), expected(&[4, 3, 2, 29, 1]));
    minutes(&mut session, 5);
    play(game(&mut session), 5);
    load(&mut session);
    session.put_away().unwrap();
    assert_eq!(saves(&rom), expected(&[5, 4, 3, 2, 29]));
    // The same progress again moves to the front instead of filling another.
    minutes(&mut session, 5);
    play(game(&mut session), 3);
    load(&mut session);
    session.put_away().unwrap();
    assert_eq!(saves(&rom), expected(&[3, 5, 4, 2, 29]));
    remove(&rom);
}

#[test]
fn a_state_slot_filled_by_somebody_else_is_kept_once() {
    let rom = battery_game("slot-backup");
    let (mut a, mut b) = (open(&rom), open(&rom));
    let slot = |suffix: &str| {
        let mut game = Game::load(&rom).unwrap();
        game.nes.load_state(&fs::read(file(&rom, suffix)).unwrap()).unwrap();
        progress_of(&game)
    };
    for progress in [1, 2] {
        play(game(&mut a), progress);
        game(&mut a).save_state(1).unwrap();
    }
    assert!(!file(&rom, ".state1.bak").exists(), "this window's own state");
    play(game(&mut b), 3);
    game(&mut b).save_state(1).unwrap();
    assert_eq!((slot(".state1"), slot(".state1.bak")), (3, 2));
    game(&mut a).load_state(1).unwrap();
    play(game(&mut a), 4);
    game(&mut a).save_state(1).unwrap();
    assert_eq!((slot(".state1"), slot(".state1.bak")), (4, 3), "this window had only loaded it");
    remove(&rom);
}

#[test]
fn opening_a_game_saves_the_one_before_it() {
    let rom = battery_game("next-game");
    let mut session = open(&rom);
    // The same game again, as when it is dropped onto its own window.
    play(game(&mut session), 1);
    session.load(&rom, false).unwrap();
    assert_eq!(progress_of(game(&mut session)), 1);
    // One that does not open: the old one goes on, and is safe already.
    let bad = elsewhere(&rom);
    fs::write(&bad, "not a game").unwrap();
    play(game(&mut session), 2);
    assert!(matches!(session.load(&bad, false), Err(OpenError::Game(_))));
    assert_eq!(progress_of(game(&mut session)), 2);
    assert_eq!(saves(&rom), listed(&[(".sav", 2)]));
    assert!(session.messages.is_empty());
    // The save changed behind its back: the window has a copy, and the game
    // opens with the other save.
    existing_save(&rom, 100);
    play(game(&mut session), 3);
    session.load(&rom, false).unwrap();
    assert_eq!(session.messages.pop().unwrap().title, MOVED);
    assert_eq!(progress_of(game(&mut session)), 100);
    assert_eq!(saves(&rom), listed(&[(".sav", 100), (" (copy 1).sav", 3)]));
    remove(&rom);
}

#[test]
fn a_conflict_is_an_error_once() {
    let rom = battery_game("conflict-once");
    let (mut a, mut b) = (Game::load(&rom).unwrap(), Game::load(&rom).unwrap());
    play(&mut a, 1);
    play(&mut b, 1);
    a.save().unwrap();
    b.save().expect("the same progress is no conflict");
    play(&mut a, 2);
    a.save().unwrap();
    play(&mut b, 3);
    let Err(SaveError::Moved { file: left_alone, copy }) = b.save() else { panic!() };
    assert_eq!((left_alone, &copy), (file(&rom, ".sav"), &file(&rom, " (copy 1).sav")));
    b.save().unwrap();
    assert_eq!(progress_of(&b), 3);
    // Deleted by the player: written again.
    fs::remove_file(file(&rom, ".sav")).unwrap();
    play(&mut a, 4);
    a.save().unwrap();
    assert_eq!(saves(&rom), listed(&[(".sav", 4), (" (copy 1).sav", 3)]));
    remove(&rom);
}

/// A player up to v0.4.0 writes what it has when it is closed, whatever is in
/// the file by then.
#[test]
fn progress_that_somebody_else_has_replaced_is_kept_on_leaving() {
    let rom = battery_game("written-over");
    existing_save(&rom, 100);
    let mut session = open(&rom);
    play(game(&mut session), 1);
    session.autosave();
    existing_save(&rom, 2);
    // Not at every autosave: the other one may still be at it.
    session.autosave();
    assert!(session.messages.is_empty());
    session.put_away().unwrap();
    assert_eq!(session.messages.pop().unwrap().title, MOVED);
    assert_eq!(saves(&rom), listed(&[(".sav", 2), (" (copy 1).sav", 1)]));
    session.put_away().unwrap();
    assert!(session.messages.is_empty());
    // The same before an import, which also keeps what it replaces itself.
    let mut session = open(&rom);
    play(game(&mut session), 3);
    session.autosave();
    existing_save(&rom, 4);
    let import = elsewhere(&rom);
    fs::write(&import, 9u64.to_le_bytes().repeat(0x400)).unwrap();
    session.import(&import, SaveKind::Battery).unwrap();
    assert_eq!(session.messages.pop().unwrap().title, MOVED);
    let all = [(".sav", 9), (".sav.bak", 4), (" (copy 1).sav", 1), (" (copy 2).sav", 3)];
    assert_eq!(saves(&rom), listed(&all));
    // A window that never wrote anything has nothing to lose.
    let mut idle = open(&rom);
    existing_save(&rom, 10);
    idle.put_away().unwrap();
    assert!(idle.messages.is_empty());
    remove(&rom);
}

#[test]
fn replaced_progress_in_a_copy_is_safe_from_later_saves() {
    let rom = battery_game("half-a-copy");
    write_state(&rom, 1, 50);
    let mut session = open(&rom);
    play(game(&mut session), 1);
    game(&mut session).load_state(1).unwrap();
    // `(replaced 1)` cannot be written. The replaced progress gets into a copy,
    // but the progress since then doesn't.
    let mut count = 0;
    let fault = move |_: Step| {
        count += 1;
        if count == 1 || count > 3 { Err(ErrorKind::StorageFull.into()) } else { Ok(()) }
    };
    with_faults(fault, || session.put_away()).unwrap_err();
    fs::remove_file(file(&rom, ".state1")).unwrap();
    session.autosave();
    session.put_away().unwrap();
    assert_eq!(saves(&rom), listed(&[(".sav", 50), (" (copy 1).sav", 1)]));
    remove(&rom);
}

#[cfg(windows)]
#[test]
fn a_save_that_another_program_holds_for_a_moment_is_waited_for() {
    use std::os::windows::fs::OpenOptionsExt;
    let rom = battery_game("held");
    existing_save(&rom, 100);
    let mut session = open(&rom);
    play(game(&mut session), 1);
    let held = fs::OpenOptions::new().read(true).share_mode(0).open(file(&rom, ".sav")).unwrap();
    // It lets go before the third try.
    let mut tries = vec![Some(held), None];
    let let_go = move |step: Step| {
        if matches!(step, Step::Busy) {
            drop(tries.pop());
        }
        Ok(())
    };
    with_faults(let_go, || session.put_away()).unwrap();
    assert!(session.messages.is_empty(), "{:?}", session.messages);
    assert_eq!(saves(&rom), listed(&[(".sav", 1)]));
    remove(&rom);
}

// ---------------------------------------- what the review before the release found

#[test]
fn a_save_changed_while_the_temporary_is_written_survives() {
    let rom = battery_game("late-external-write");
    existing_save(&rom, 100);
    let mut s = open(&rom);
    play(game(&mut s), 1);

    let other = rom.clone();
    with_faults(
        fail_at(1, move |step| {
            assert!(matches!(step, Step::Written(_)));
            existing_save(&other, 2);
            Ok(())
        }),
        || s.autosave(),
    );

    s.put_away().unwrap();
    let found = saves(&rom);
    assert!(found.values().any(|&p| p == 1), "{found:?}");
    assert!(found.values().any(|&p| p == 2), "{found:?}");
    remove(&rom);
}

/// D2. Another disk's save lies next to the game when it is opened.
#[test]
fn replacing_a_disk_does_not_mount_the_previous_games_save() {
    let rom = battery_game("replaced-disk");
    let disk = rom.with_file_name("Game.fds");
    fs::write(rom.with_file_name("disksys.rom"), [0xea; 0x2000]).unwrap();
    let side = |name: u8| {
        let mut bytes = b"\x01*NINTENDO-HVC*\x01".to_vec();
        bytes.extend([name; 3]);
        bytes.resize(65500, 0);
        bytes
    };
    fs::write(&disk, side(b'A')).unwrap();
    let old = Game::load(&disk).unwrap().nes.battery_ram().unwrap().to_vec();
    fs::write(file(&disk, ".sav"), &old).unwrap();
    fs::write(&disk, side(b'B')).unwrap();
    let fresh = crate::game::open_rom(&disk).unwrap();
    assert!(fresh.is_battery_of_another_game(&old));
    let mut game = Game::load(&disk).unwrap();
    assert!(game.save_refused);
    assert!(game.nes.battery_ram() == fresh.battery_ram());
    game.save().unwrap();
    assert!(fs::read(file(&disk, ".sav")).unwrap() == old);
    // What the new game saves does not take the other one's place without a backup.
    let mut played = fresh.battery_ram().unwrap().to_vec();
    *played.last_mut().unwrap() = 1;
    assert_eq!(game.nes.load_battery_ram(&played), BatteryFit::Exact);
    game.save().unwrap();
    assert!(fs::read(file(&disk, ".sav")).unwrap() == played);
    assert!(fs::read(file(&disk, ".sav.bak")).unwrap() == old);
    remove(&rom);
}

#[test]
fn an_import_cannot_continue_the_old_disks_write() {
    let rom = battery_game("disk-write-import");
    let disk = rom.with_file_name("Game.fds");
    let mut image = b"\x01*NINTENDO-HVC*\x01ABC".to_vec();
    image.resize(65500, 0);
    fs::write(&disk, image).unwrap();

    let mut bios = vec![0xea; 0x2000];
    bios[..3].copy_from_slice(&[0x4c, 0x00, 0xe0]);
    bios[0x1ffc..0x1ffe].copy_from_slice(&[0x00, 0xe0]);
    fs::write(rom.with_file_name("disksys.rom"), bios).unwrap();

    let mut g = Game::load(&disk).unwrap();
    let wanted = g.nes.battery_ram().unwrap().to_vec();
    let import = elsewhere(&rom);
    fs::write(&import, &wanted).unwrap();

    g.nes.cart.cpu_write(0x4023, 0x83);
    g.nes.cart.cpu_write(0x4025, 0x6d);
    for _ in 0..700_000 {
        g.nes.cart.cpu_clock();
        if g.nes.cart.cpu_read(0x4030, 0) & 2 != 0 {
            break;
        }
    }
    assert_eq!(g.nes.cart.cpu_read(0x4031, 0), 0x80);

    g.nes.cart.cpu_write(0x4024, 0x5a);
    g.nes.cart.cpu_write(0x4025, 0x69);
    for _ in 0..149 {
        g.nes.cart.cpu_clock();
    }

    if g.import(&import, SaveKind::Battery).is_ok() {
        g.nes.run_cycles(300);
        assert!(g.nes.battery_ram().unwrap() == wanted);
        g.save().unwrap();
        assert!(fs::read(file(&disk, ".sav")).unwrap() == wanted);
    } else {
        assert!(!file(&disk, ".sav").exists());
    }
    remove(&rom);
}

#[test]
fn emergency_copy_keeps_progress_missing_from_the_known_file() {
    let rom = battery_game("replaced-external-failure");
    write_state(&rom, 1, 50);
    let mut s = open(&rom);

    play(game(&mut s), 1);
    s.autosave();
    game(&mut s).load_state(1).unwrap();
    existing_save(&rom, 2);

    with_faults(fail_at(1, break_step), || s.put_away()).unwrap();

    fs::remove_file(file(&rom, ".state1")).unwrap();
    let found = saves(&rom);
    for expected in [1, 2, 50] {
        assert!(
            found.values().any(|&p| p == expected),
            "missing {expected}: {found:?}"
        );
    }
    remove(&rom);
}

#[test]
fn a_failed_switch_does_not_end_protection_of_the_old_game() {
    let rom = battery_game("failed-switch-overwrite");
    let mut s = open(&rom);
    play(game(&mut s), 1);
    s.autosave();

    let bad = elsewhere(&rom);
    fs::write(&bad, b"not a game").unwrap();
    assert!(matches!(s.load(&bad, false), Err(OpenError::Game(_))));

    existing_save(&rom, 2);
    s.put_away().unwrap();
    assert_eq!(
        saves(&rom),
        listed(&[(".sav", 2), (" (copy 1).sav", 1)])
    );
    remove(&rom);
}

#[cfg(unix)]
#[test]
fn a_state_backup_link_cannot_overwrite_another_save() {
    use std::os::unix::fs::symlink;

    let rom = battery_game("state-backup-link");
    let other = battery_game("state-backup-link-target");
    existing_save(&other, 77);
    write_state(&rom, 1, 1);

    let target = file(&other, ".sav");
    let before = fs::read(&target).unwrap();
    symlink(&target, file(&rom, ".state1.bak")).unwrap();

    let mut g = Game::load(&rom).unwrap();
    play(&mut g, 2);
    let _ = g.save_state(1);

    assert!(fs::read(&target).unwrap() == before);
    remove(&rom);
    remove(&other);
}

#[test]
fn a_failed_full_ram_import_restores_the_work_bank_too() {
    let rom = battery_game("mixed-ram-import");
    let mut image = fs::read(&rom).unwrap();
    image[6] = 0x12; // MMC1, battery
    image[7] = 0x08; // NES 2.0
    image[10] = 0x77;
    image[11] = 7;
    fs::write(&rom, image).unwrap();

    let mut g = Game::load(&rom).unwrap();
    assert_eq!(g.nes.battery_ram().unwrap().len(), 0x2000);
    g.nes.cart.cpu_write(0x6000, 0x37);
    assert_eq!(g.nes.peek(0x6000), 0x37);

    let import = elsewhere(&rom);
    fs::write(&import, vec![0x93; 0x4000]).unwrap();
    let before = g.nes.save_state();

    let result = with_faults(
        |_| Err(ErrorKind::StorageFull.into()),
        || g.import(&import, SaveKind::Battery),
    );
    assert!(result.is_err());
    assert_eq!(g.nes.peek(0x6000), 0x37);
    assert!(g.nes.save_state() == before);
    remove(&rom);
}

#[test]
fn failed_f5_keeps_both_previous_states() {
    let rom = battery_game("failed-f5-backup");
    write_state(&rom, 1, 1);
    let slot = file(&rom, ".state1");
    let backup = file(&rom, ".state1.bak");
    let a = fs::read(&slot).unwrap();
    fs::write(&backup, &a).unwrap();

    write_state(&rom, 1, 2);
    let b = fs::read(&slot).unwrap();
    let mut g = Game::load(&rom).unwrap();
    play(&mut g, 3);

    // Backup write and rename, then slot write and failing rename.
    let result = with_faults(fail_at(4, break_step), || g.save_state(1));
    assert!(result.is_err());
    assert!(fs::read(&slot).unwrap() == b);
    assert!(fs::read(&backup).unwrap() == a);
    remove(&rom);
}

#[test]
fn generated_backups_can_be_dropped_to_restore_them() {
    for name in ["Game.nes.sav.bak", "Game.nes.sav.bak2",
                 "Game.nes.sav.bak17"] {
        assert_eq!(
            SaveKind::from_path(Path::new(name)),
            Some(SaveKind::Battery),
            "{name}"
        );
    }
    for slot in 1..=4 {
        let name = format!("Game.nes.state{slot}.bak");
        assert_eq!(
            SaveKind::from_path(Path::new(&name)),
            Some(SaveKind::State),
            "{name}"
        );
    }
    for name in ["notes.bak", "Game.nes.bak", "Game.nes.state9.bak"] {
        assert_eq!(SaveKind::from_path(Path::new(name)), None);
    }
}
