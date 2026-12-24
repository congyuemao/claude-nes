//! Why a file does not run, told to the player: what the file is, and what is
//! missing. Front ends can match on [`Refusal`] or show its text, which is
//! English followed by Chinese ([`Refusal::english`], [`Refusal::chinese`]).

use std::fmt;

use crate::mappers::{board_name, CartError};
use crate::rom::{ConsoleType, RomError, RomInfo};
use crate::vs::VsSystem;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not a NES file at all. What it is instead, if its first bytes tell.
    NotAGame(Option<Lookalike>),
    /// A NES file whose header or size cannot be right.
    Damaged(Damage),
    /// The file is shorter than its header says, and the part that is there
    /// cannot start. Sizes of the whole file in bytes.
    Truncated { expected: usize, found: usize },
    /// A Famicom Disk System image, which needs the BIOS.
    NeedsFdsBios,
    /// A game for a machine that is not emulated.
    OtherConsole(ConsoleType),
    /// The console is emulated, the board in this cartridge is not.
    UnsupportedBoard { mapper: u16, submapper: u8, console: ConsoleType },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Damage {
    /// Not even a header fits. The size of the file in bytes.
    TooShort(usize),
    /// "NES" is there, the byte after it is wrong.
    Signature,
    /// The header declares more than any cartridge ever held.
    ImpossibleSize,
    /// The header declares no program.
    NoProgram,
}

/// Files that people take for games, with the bytes they start with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookalike {
    Unif,
    Nsf,
    Archive,
    Patch,
}

impl Lookalike {
    fn of(data: &[u8]) -> Option<Lookalike> {
        const STARTS: [(&[u8], Lookalike); 9] = [
            (b"UNIF", Lookalike::Unif),
            (b"NESM\x1a", Lookalike::Nsf),
            (b"PK\x03\x04", Lookalike::Archive),
            (b"Rar!", Lookalike::Archive),
            (b"7z\xbc\xaf\x27\x1c", Lookalike::Archive),
            (b"\x1f\x8b", Lookalike::Archive),
            (b"PATCH", Lookalike::Patch),
            (b"BPS1", Lookalike::Patch),
            (b"UPS1", Lookalike::Patch),
        ];
        STARTS.iter().find(|(start, _)| data.starts_with(start)).map(|&(_, what)| what)
    }
}

impl Refusal {
    /// What is wrong with `data`, which `rom::parse` turned down.
    pub(crate) fn unreadable(data: &[u8], error: RomError) -> Refusal {
        match error {
            RomError::BadMagic | RomError::TooShort if Lookalike::of(data).is_some() => {
                Refusal::NotAGame(Lookalike::of(data))
            }
            RomError::BadMagic if data.starts_with(b"NES") => Refusal::Damaged(Damage::Signature),
            RomError::BadMagic => Refusal::NotAGame(None),
            RomError::TooShort => Refusal::Damaged(Damage::TooShort(data.len())),
            RomError::Truncated { expected, actual } => Refusal::Truncated { expected, found: actual },
            RomError::ImpossibleSize => Refusal::Damaged(Damage::ImpossibleSize),
            RomError::NoProgram => Refusal::Damaged(Damage::NoProgram),
        }
    }

    /// The machine `info` was made for, if it is one that is not emulated.
    pub(crate) fn of_console(info: &RomInfo) -> Option<Refusal> {
        match info.console_type {
            // Their CPU or PPU differs so much that nothing would work.
            console @ ConsoleType::Extended(9..=12) => Some(Refusal::OtherConsole(console)),
            console @ ConsoleType::VsSystem(VsSystem { dual: true, .. }) => Some(Refusal::OtherConsole(console)),
            _ => None,
        }
    }

    pub(crate) fn of_board(info: &RomInfo, error: CartError) -> Refusal {
        let CartError::UnsupportedMapper { mapper, submapper } = error;
        Refusal::UnsupportedBoard { mapper, submapper, console: info.console_type }
    }

    /// A word for each kind, for programs.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::NotAGame(_) => "not-a-game",
            Refusal::Damaged(_) => "damaged",
            Refusal::Truncated { .. } => "truncated",
            Refusal::NeedsFdsBios => "needs-fds-bios",
            Refusal::OtherConsole(_) => "other-console",
            Refusal::UnsupportedBoard { .. } => "unsupported-board",
        }
    }

    pub fn english(&self) -> String {
        match self {
            Refusal::NotAGame(None) => "This is not a NES game: a .nes file starts with a NES header.".into(),
            Refusal::NotAGame(Some(what)) => match what {
                Lookalike::Unif => "This game is in the UNIF format, which is not supported. Look for it as a .nes file.",
                Lookalike::Nsf => "This is an NSF music file, not a game.",
                Lookalike::Archive => "This is a compressed archive. Unpack it and open the game inside.",
                Lookalike::Patch => "This is a patch, not a game. Apply it to the game it was made for first.",
            }
            .into(),
            Refusal::Damaged(what) => match what {
                Damage::TooShort(found) => {
                    format!("The file is damaged: it has only {found} bytes, too few for any NES game.")
                }
                Damage::Signature => "The file is damaged: its NES header starts with the wrong bytes.".into(),
                Damage::ImpossibleSize => {
                    "The file is damaged: its header declares a size that no cartridge ever had.".into()
                }
                Damage::NoProgram => "The file is damaged: its header declares no program (PRG ROM).".into(),
            },
            Refusal::Truncated { expected, found } => format!(
                "The file is incomplete: by its header it should have {expected} bytes, but it has only {found}. \
                 Get a complete copy."
            ),
            Refusal::NeedsFdsBios => {
                "This is a Famicom Disk System image. It needs the FDS BIOS (disksys.rom).".into()
            }
            Refusal::OtherConsole(ConsoleType::VsSystem(_)) => {
                "This game is for the Vs. DualSystem arcade machine: two consoles with two screens running together. \
                 Only games for a single console (Vs. UniSystem) are supported."
                    .into()
            }
            Refusal::OtherConsole(console) => {
                format!("This game is for {}, which is not a NES and is not supported.", console_name(*console).0)
            }
            Refusal::UnsupportedBoard { mapper, submapper, console } => {
                let origin = match console {
                    ConsoleType::Nes => String::new(),
                    other => format!("This is a game for {}. ", console_name(*other).0),
                };
                let name = board_name(*mapper).map(|(english, _)| format!(", {english}")).unwrap_or_default();
                format!(
                    "{origin}The circuit board in this cartridge is not supported yet: \
                     unsupported mapper {mapper} (submapper {submapper}){name}."
                )
            }
        }
    }

    pub fn chinese(&self) -> String {
        match self {
            Refusal::NotAGame(None) => "这不是 NES 游戏：.nes 文件的开头应该有 NES 文件头。".into(),
            Refusal::NotAGame(Some(what)) => match what {
                Lookalike::Unif => "这是 UNIF 格式的游戏，暂不支持，请换用 .nes 格式的文件。",
                Lookalike::Nsf => "这是 NSF 音乐文件，不是游戏。",
                Lookalike::Archive => "这是压缩包，请先解压，再打开里面的游戏。",
                Lookalike::Patch => "这是补丁，不是游戏，请先把它打到对应的游戏上。",
            }
            .into(),
            Refusal::Damaged(what) => match what {
                Damage::TooShort(found) => format!("文件已损坏：只有 {found} 字节，装不下任何 NES 游戏。"),
                Damage::Signature => "文件已损坏：NES 文件头的开头不对。".into(),
                Damage::ImpossibleSize => "文件已损坏：文件头里写的容量不可能存在。".into(),
                Damage::NoProgram => "文件已损坏：文件头里写着没有程序（PRG ROM）。".into(),
            },
            Refusal::Truncated { expected, found } => {
                format!("文件不完整：按文件头应有 {expected} 字节，实际只有 {found} 字节，请换一份完整的文件。")
            }
            Refusal::NeedsFdsBios => "这是磁碟机游戏，需要磁碟机的 BIOS（disksys.rom）。".into(),
            Refusal::OtherConsole(ConsoleType::VsSystem(_)) => {
                "这是任天堂 Vs. DualSystem 街机的游戏，要两台主机和两个屏幕同时运行。本模拟器只支持单主机的 Vs. UniSystem 游戏。"
                    .into()
            }
            Refusal::OtherConsole(console) => {
                format!("这个游戏是给{}用的，它不是红白机，暂不支持。", console_name(*console).1)
            }
            Refusal::UnsupportedBoard { mapper, console, .. } => {
                let origin = match console {
                    ConsoleType::Nes => String::new(),
                    other => format!("这是{}的游戏。", console_name(*other).1),
                };
                let name = board_name(*mapper).map(|(_, chinese)| format!("，{chinese}")).unwrap_or_default();
                format!("{origin}暂不支持这张卡带里的电路板（mapper {mapper}{name}）。")
            }
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.english(), self.chinese())
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> String {
        refusal.to_string()
    }
}

/// The console a file names, in English and Chinese. The names of the
/// extended types are those of the NES 2.0 specification.
fn console_name(console: ConsoleType) -> (&'static str, &'static str) {
    match console {
        ConsoleType::Nes => ("the NES", "红白机"),
        ConsoleType::VsSystem(_) => ("the Vs. System arcade machine", "任天堂 Vs. System 街机"),
        ConsoleType::Playchoice10 => ("the PlayChoice-10 arcade machine", "任天堂 PlayChoice-10 街机"),
        ConsoleType::Extended(3) => ("a Famiclone with a decimal mode CPU", "带十进制运算的兼容机"),
        ConsoleType::Extended(4) => ("a NES with the EPSM sound module", "加装 EPSM 音源的红白机"),
        ConsoleType::Extended(5) => ("a V.R. Technology VT01 Famiclone", "VT01 兼容机"),
        ConsoleType::Extended(6) => ("a V.R. Technology VT02 Famiclone", "VT02 兼容机"),
        ConsoleType::Extended(7) => ("a V.R. Technology VT03 Famiclone", "VT03 兼容机"),
        ConsoleType::Extended(8) => ("a V.R. Technology VT09 Famiclone", "VT09 兼容机"),
        ConsoleType::Extended(9) => ("a V.R. Technology VT32 console", "VT32 游戏机"),
        ConsoleType::Extended(10) => ("a V.R. Technology VT369 console", "VT369 游戏机"),
        ConsoleType::Extended(11) => ("a UMC UM6578 console", "UM6578 游戏机"),
        ConsoleType::Extended(12) => ("the Famicom Network System", "红白机网络系统"),
        ConsoleType::Extended(_) => ("an unknown console", "未知的游戏机"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A NES 2.0 image with 32 KiB of PRG that starts at $8000 and 8 KiB of CHR.
    fn image(mapper: u16, submapper: u8, console: u8, extended: u8) -> Vec<u8> {
        let mut data = vec![0; 16 + 0xA000];
        data[..6].copy_from_slice(b"NES\x1a\x02\x01");
        data[6] = (mapper << 4) as u8;
        data[7] = (mapper & 0xF0) as u8 | 8 | console;
        data[8] = submapper << 4 | (mapper >> 8) as u8;
        data[13] = extended;
        data[16 + 0x7FFD] = 0x80;
        data
    }

    fn refusal(data: &[u8]) -> Refusal {
        crate::load(data).err().expect("refused")
    }

    /// English first, then Chinese, both short enough for a message box.
    fn check_text(refusal: &Refusal) -> String {
        let text = refusal.to_string();
        let (english, chinese) = (refusal.english(), refusal.chinese());
        assert_eq!(text, format!("{english} {chinese}"));
        assert!(english.ends_with('.') && chinese.ends_with('。'), "{text}");
        assert!(!english.contains(|c: char| c >= '\u{2E80}'), "{english}");
        assert!(chinese.contains(|c: char| ('\u{4E00}'..='\u{9FFF}').contains(&c)), "{chinese}");
        assert!(english.len() < 220 && chinese.chars().count() < 90, "{text}");
        text
    }

    #[test]
    fn an_unknown_board_is_named() {
        let error = refusal(&image(163, 0, 0, 0));
        assert_eq!(error, Refusal::UnsupportedBoard { mapper: 163, submapper: 0, console: ConsoleType::Nes });
        assert_eq!(error.code(), "unsupported-board");
        let text = check_text(&error);
        // `nes-headless scan` counts these by the words.
        assert!(text.contains("unsupported mapper 163 (submapper 0), Nanjing"), "{text}");
        assert!(text.contains("mapper 163，南晶"), "{text}");
        // A number without a known name.
        let text = check_text(&refusal(&image(700, 3, 0, 0)));
        assert!(text.contains("unsupported mapper 700 (submapper 3).") && text.contains("（mapper 700）"), "{text}");
    }

    #[test]
    fn other_machines_are_named_with_their_boards() {
        let text = check_text(&refusal(&image(700, 0, 2, 0)));
        assert!(text.contains("PlayChoice-10") && text.contains("mapper 700"), "{text}");
        let text = check_text(&refusal(&image(700, 0, 1, 0)));
        assert!(text.contains("Vs. System arcade") && text.contains("Vs. System 街机"), "{text}");
        let text = check_text(&refusal(&image(700, 0, 3, 7)));
        assert!(text.contains("VT03 Famiclone") && text.contains("VT03 兼容机"), "{text}");
    }

    #[test]
    fn machines_with_another_cpu_or_ppu_are_refused_whatever_the_board() {
        for (extended, name) in [(9, "VT32"), (10, "VT369"), (11, "UM6578"), (12, "Network System")] {
            let error = refusal(&image(0, 0, 3, extended));
            assert_eq!(error, Refusal::OtherConsole(ConsoleType::Extended(extended)));
            assert!(check_text(&error).contains(name));
        }
        // Famiclones that run ordinary games, and the values that only repeat
        // what byte 7 can say.
        for extended in 0..=8 {
            assert!(crate::load(&image(0, 0, 3, extended)).is_ok(), "{extended}");
        }
    }

    #[test]
    fn a_dualsystem_game_is_refused_as_such() {
        for system_type in [0x50, 0x60] {
            let error = refusal(&image(99, 0, 1, system_type));
            assert_eq!(error.code(), "other-console");
            assert!(check_text(&error).contains("DualSystem"));
        }
        assert!(crate::load(&image(99, 0, 1, 0x00)).is_ok());
    }

    #[test]
    fn damaged_headers_say_so() {
        let good = image(0, 0, 0, 0);
        assert!(crate::load(&good).is_ok());
        assert_eq!(refusal(&good[..7]), Refusal::Damaged(Damage::TooShort(7)));
        assert_eq!(refusal(&[]), Refusal::Damaged(Damage::TooShort(0)));
        let mut signature = good.clone();
        signature[3] = 0;
        assert_eq!(refusal(&signature), Refusal::Damaged(Damage::Signature));
        let mut huge = good.clone();
        (huge[4], huge[9]) = (0xFF, 0x0F);
        assert_eq!(refusal(&huge), Refusal::Damaged(Damage::ImpossibleSize));
        let mut empty = good;
        empty[4] = 0;
        assert_eq!(refusal(&empty), Refusal::Damaged(Damage::NoProgram));
        for damage in [Damage::TooShort(7), Damage::Signature, Damage::ImpossibleSize, Damage::NoProgram] {
            check_text(&Refusal::Damaged(damage));
        }
    }

    #[test]
    fn other_files_are_recognised() {
        for (start, what) in [
            (&b"UNIF"[..], Lookalike::Unif),
            (b"NESM\x1a", Lookalike::Nsf),
            (b"PK\x03\x04", Lookalike::Archive),
            (b"PATCH", Lookalike::Patch),
        ] {
            for length in [start.len(), 40_000] {
                let mut data = start.to_vec();
                data.resize(length, 0);
                let error = refusal(&data);
                assert_eq!(error, Refusal::NotAGame(Some(what)));
                check_text(&error);
            }
        }
        let error = refusal(&[0x78; 100]);
        assert_eq!(error, Refusal::NotAGame(None));
        check_text(&error);
        let mut disk = b"FDS\x1a\x01".to_vec();
        disk.resize(16, 0);
        disk.extend_from_slice(b"\x01*NINTENDO-HVC*");
        disk.resize(16 + 65500, 0);
        assert_eq!(refusal(&disk), Refusal::NeedsFdsBios);
        check_text(&Refusal::NeedsFdsBios);
    }

    #[test]
    fn a_file_without_its_end_is_refused_only_if_it_cannot_start() {
        let whole = image(0, 0, 0, 0);
        let expected = whole.len();
        // The reset vector is at the end of the PRG ROM.
        for found in [16, 16 + 100, 16 + 0x4000, 16 + 0x7FFC] {
            let error = refusal(&whole[..found]);
            assert_eq!(error, Refusal::Truncated { expected, found });
            let text = check_text(&error);
            assert!(text.contains(&expected.to_string()) && text.contains(&found.to_string()), "{text}");
        }
        // Some pictures are missing. Such dumps start, and always did.
        assert!(crate::load(&whole[..16 + 0x9000]).is_ok());
        // A trainer counts as well.
        let mut trained = whole.clone();
        trained[6] |= 4;
        assert_eq!(refusal(&trained[..200]), Refusal::Truncated { expected: expected + 512, found: 200 });
        assert_eq!(refusal(&trained[..0x5000]), Refusal::Truncated { expected: expected + 512, found: 0x5000 });
        // A board that starts in its first bank does not need the rest.
        let mut axrom = image(7, 0, 0, 0);
        axrom[4] = 4;
        assert!(crate::load(&axrom).is_ok());
    }

    /// The names of machines and boards must exist in both languages.
    #[test]
    fn every_text_has_both_languages() {
        for console in [ConsoleType::Nes, ConsoleType::VsSystem(VsSystem::PLAIN), ConsoleType::Playchoice10]
            .into_iter()
            .chain((0..16).map(ConsoleType::Extended))
        {
            check_text(&Refusal::OtherConsole(console));
            for mapper in 0..=512 {
                check_text(&Refusal::UnsupportedBoard { mapper, submapper: 15, console });
            }
        }
    }
}
