//! The command line: every word is checked before anything runs, so a typing
//! mistake is an error and never a silent default.

use std::str::FromStr;

use crate::script::Script;

pub struct Args {
    words: Vec<(&'static str, String)>,
    options: Vec<(&'static str, String)>,
    switches: Vec<&'static str>,
}

impl Args {
    /// Sort `raw` into the positional `words`, the `options` that take a
    /// value and the `switches` that don't. A last word called "name..." can
    /// be given several times. The error lists every mistake.
    pub fn parse(
        raw: &[String],
        words: &[&'static str],
        options: &[&'static str],
        switches: &[&'static str],
    ) -> Result<Args, String> {
        let mut args = Args { words: Vec::new(), options: Vec::new(), switches: Vec::new() };
        let mut mistakes = Vec::new();
        let mut rest = raw.iter().peekable();
        while let Some(word) = rest.next() {
            if !word.starts_with('-') {
                let last = words.last().filter(|name| name.ends_with("..."));
                match words.get(args.words.len()).or(last) {
                    Some(&name) => args.words.push((name, word.clone())),
                    None => mistakes.push(format!("unexpected argument \"{word}\"")),
                }
            } else if let Some(&name) = switches.iter().find(|&&s| s == word) {
                if args.switches.contains(&name) {
                    mistakes.push(format!("{name} is given twice"));
                }
                args.switches.push(name);
            } else if let Some(&name) = options.iter().find(|&&o| o == word) {
                match rest.next_if(|value| !value.starts_with("--")) {
                    Some(value) if !value.is_empty() => {
                        if args.option(name).is_some() {
                            mistakes.push(format!("{name} is given twice"));
                        }
                        args.options.push((name, value.clone()));
                    }
                    _ => mistakes.push(format!("{name} needs a value")),
                }
            } else {
                mistakes.push(format!("unknown option \"{word}\""));
            }
        }
        for name in words.iter().skip(args.words.len()) {
            mistakes.push(format!("<{name}> is missing"));
        }
        if mistakes.is_empty() {
            Ok(args)
        } else {
            Err(mistakes.join("\n"))
        }
    }

    pub fn word(&self, name: &str) -> &str {
        self.words.iter().find(|(n, _)| *n == name).map_or("", |(_, v)| v)
    }

    pub fn words(&self, name: &str) -> Vec<&str> {
        self.words.iter().filter(|(n, _)| *n == name).map(|(_, v)| v.as_str()).collect()
    }

    pub fn option(&self, name: &str) -> Option<&str> {
        self.options.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    pub fn has(&self, name: &str) -> bool {
        self.switches.contains(&name)
    }

    /// The value of a number option, if it is given.
    pub fn number<T: FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        self.option(name)
            .map(|text| whole_number(text).ok_or_else(|| format!("{name}: \"{text}\" is not a valid number")))
            .transpose()
    }

    /// Like `number`, for options where 0 makes no sense.
    pub fn positive<T: FromStr + Default + PartialEq>(&self, name: &str) -> Result<Option<T>, String> {
        match self.number(name)? {
            Some(n) if n == T::default() => Err(format!("{name} must be at least 1")),
            n => Ok(n),
        }
    }

    /// The positional frame count, at least 1.
    pub fn frames(&self) -> Result<u32, String> {
        let text = self.word("frames");
        whole_number(text)
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("\"{text}\" is not a valid number of frames"))
    }

    /// `--input` for a run of `frames` frames.
    pub fn script(&self, frames: u32) -> Result<Script, String> {
        let Some(text) = self.option("--input") else { return Ok(Script::default()) };
        let script = Script::parse(text).map_err(|e| format!("--input: {}", e.join("\n--input: ")))?;
        match script.beyond(frames) {
            Some(e) => Err(format!("--input: {e}")),
            None => Ok(script),
        }
    }
}

/// A number written with decimal digits only (`parse` alone also takes "+5").
pub fn whole_number<T: FromStr>(text: &str) -> Option<T> {
    text.bytes().all(|b| b.is_ascii_digit()).then(|| text.parse().ok()).flatten()
}

/// Exactly `digits` hexadecimal digits.
pub fn hex_number(text: &str, digits: usize) -> Option<u32> {
    (text.len() == digits && text.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(text, 16).ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Args, String> {
        let raw: Vec<String> = line.split_whitespace().map(String::from).collect();
        Args::parse(&raw, &["rom", "frames"], &["--png", "--every", "--input"], &["--ntsc"])
    }

    #[test]
    fn sorts_words_options_and_switches_in_any_order() {
        let a = parse("--ntsc a.nes --every 5 60 --png out.png").unwrap();
        assert_eq!((a.word("rom"), a.frames()), ("a.nes", Ok(60)));
        assert_eq!((a.option("--png"), a.number("--every")), (Some("out.png"), Ok(Some(5u32))));
        assert!(a.has("--ntsc") && a.option("--input").is_none());
        assert_eq!(a.script(60), Ok(Script::default()));
    }

    #[test]
    fn every_mistake_is_named() {
        let error = |line| parse(line).err().expect(line);
        assert_eq!(error("a.nes 60 --frmes 5"), "unknown option \"--frmes\"\nunexpected argument \"5\"");
        assert_eq!(error("a.nes"), "<frames> is missing");
        assert_eq!(error("a.nes 60 90"), "unexpected argument \"90\"");
        assert_eq!(error("a.nes 60 -ntsc"), "unknown option \"-ntsc\"");
        assert_eq!(error("a.nes -5"), "unknown option \"-5\"\n<frames> is missing");
        assert_eq!(error("a.nes 60 --png"), "--png needs a value");
        assert_eq!(error("a.nes 60 --png --ntsc"), "--png needs a value");
        assert_eq!(error("a.nes 60 --png a --png b"), "--png is given twice");
        assert_eq!(error("a.nes 60 --ntsc --ntsc"), "--ntsc is given twice");
    }

    #[test]
    fn a_last_word_with_dots_repeats() {
        let raw = |words: &[&str]| words.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        let parse = |words: &[&str]| Args::parse(&raw(words), &["list..."], &[], &[]);
        assert_eq!(parse(&["a", "b", "c"]).unwrap().words("list..."), ["a", "b", "c"]);
        assert_eq!(parse(&[]).err().unwrap(), "<list...> is missing");
    }

    #[test]
    fn garbled_numbers_are_errors_not_defaults() {
        for bad in ["abc", "0", "+5", "1.5", "60x", "4294967296"] {
            assert!(parse(&format!("a.nes {bad}")).unwrap().frames().is_err(), "{bad}");
        }
        let every = |v: &str| parse(&format!("a.nes 60 --every {v}")).unwrap().positive::<u32>("--every");
        assert_eq!(every("2"), Ok(Some(2)));
        assert_eq!(every("0"), Err("--every must be at least 1".into()));
        assert_eq!(every("x"), Err("--every: \"x\" is not a valid number".into()));
    }

    #[test]
    fn input_scripts_are_checked_against_the_run() {
        let script = |v: &str| parse(&format!("a.nes 60 --input {v}")).unwrap().script(60);
        assert!(script("0=A;59=").is_ok());
        assert!(script("60=A").unwrap_err().contains("60"));
        assert!(script("5=Q").unwrap_err().starts_with("--input: "));
    }

    #[test]
    fn hex_needs_the_exact_length() {
        assert_eq!(hex_number("29C31ED3", 8), Some(0x29C3_1ED3));
        for bad in ["29C31ED", "029C31ED3", "+9C31ED3", "29C31EDG", ""] {
            assert_eq!(hex_number(bad, 8), None, "{bad}");
        }
    }
}
