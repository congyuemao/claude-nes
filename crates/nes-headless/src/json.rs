//! Just enough JSON for the reports: string escaping.

/// `s` as the contents of a JSON string (ASCII only, so any reader copes).
pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7E => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_quotes_controls_and_non_ascii() {
        assert_eq!(super::escape("a\"b\\c\nd\te\r"), r#"a\"b\\c\nd\te"#);
        assert_eq!(super::escape("\u{e9}"), concat!("\\", "u00e9"));
    }
}
