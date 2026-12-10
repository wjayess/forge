//! The game's own words: `Interface\FrameXML\GlobalStrings.lua`, the file the client's
//! interface reads every line of text from ("Binds when picked up", "%d Armor", "%d sec"),
//! as a table of templates by key, and [`fill`], which puts numbers into one as the client's
//! `printf` does.

use std::collections::HashMap;

use anyhow::{Context, Result};
use benilla_formats::{Chain, TokenNumber};

const FILE: &str = "Interface\\FrameXML\\GlobalStrings.lua";

/// Every `KEY = "text";` line of the client's GlobalStrings.lua.
#[derive(Default)]
pub struct GameStrings(HashMap<String, String>);

impl GameStrings {
    pub fn read(chain: &mut Chain) -> Result<Self> {
        let bytes = chain.read_file(FILE).with_context(|| format!("reading {FILE}"))?;
        Ok(Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    /// The file's lines of the shape `KEY = "text";` (anything else in it is skipped).
    pub fn parse(lua: &str) -> Self {
        Self(lua.lines().filter_map(line).collect())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str)
    }
}

/// One line's key and text, with Lua's escapes read (`\"`, `\\`, `\n`).
fn line(line: &str) -> Option<(String, String)> {
    let (key, rest) = line.split_once(" = \"")?;
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
        return None;
    }
    let mut text = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some((key.to_string(), text)),
            '\\' => match chars.next()? {
                'n' => text.push('\n'),
                c => text.push(c),
            },
            c => text.push(c),
        }
    }
}

/// `template` with its `%` holes filled from `args`, in order (or by `%N$`): `%d` a whole
/// number, `%.Nf` one with N decimals (6 when not said), `%%` a percent sign. A hole with no
/// number left stays as written.
pub fn fill(template: &str, args: &[TokenNumber]) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let mut next = 0;
    let mut rest = template;
    while let Some(at) = rest.find('%') {
        out.push_str(&rest[..at]);
        let hole = &rest[at..];
        match Hole::read(hole) {
            Some(h) if h.kind == '%' => {
                out.push('%');
                rest = &hole[h.len..];
            }
            Some(h) => {
                let index = h.position.unwrap_or_else(|| {
                    next += 1;
                    next
                });
                match args.get(index.wrapping_sub(1)) {
                    Some(n) => out.push_str(&h.show(n)),
                    None => out.push_str(&hole[..h.len]),
                }
                rest = &hole[h.len..];
            }
            None => {
                out.push('%');
                rest = &hole[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// One `%…` hole of a template.
struct Hole {
    /// Its length in the template, `%` included.
    len: usize,
    /// `%2$d`: the argument it names (from 1).
    position: Option<usize>,
    /// `%.1f`: the decimals.
    decimals: Option<usize>,
    /// `d`, `f` or `%`.
    kind: char,
}

impl Hole {
    /// The hole `text` starts with (`text[0]` is its `%`), or `None` for a shape this doesn't
    /// fill.
    fn read(text: &str) -> Option<Self> {
        let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
        let mut at = 1;
        let mut position = None;
        let n = digits(&text[at..]);
        if n > 0 && text[at + n..].starts_with('$') {
            position = text[at..at + n].parse().ok();
            at += n + 1;
        } else {
            // A width: read past it.
            at += n;
        }
        let mut decimals = None;
        if text[at..].starts_with('.') {
            let n = digits(&text[at + 1..]);
            decimals = text[at + 1..at + 1 + n].parse().ok();
            at += 1 + n;
        }
        let kind = match text[at..].chars().next()? {
            'd' | 'i' | 'u' => 'd',
            'f' => 'f',
            '%' if at == 1 => '%',
            _ => return None,
        };
        Some(Self { len: at + 1, position, decimals, kind })
    }

    fn show(&self, n: &TokenNumber) -> String {
        match (self.kind, n) {
            ('d', TokenNumber::Int(v)) => v.to_string(),
            ('d', TokenNumber::Float(v)) => (*v as i64).to_string(),
            (_, TokenNumber::Int(v)) => format!("{:.*}", self.decimals.unwrap_or(6), *v as f64),
            (_, TokenNumber::Float(v)) => format!("{:.*}", self.decimals.unwrap_or(6), v),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_read_with_their_escapes() {
        let s = GameStrings::parse(
            "-- a comment\nARMOR_TEMPLATE = \"%d Armor\"; -- Item's armor\nQUOTED = \"a \\\"b\\\"\\nc\";\nlocal x = \"no\";\nBROKEN = \"no end",
        );
        assert_eq!(s.get("ARMOR_TEMPLATE"), Some("%d Armor"));
        assert_eq!(s.get("QUOTED"), Some("a \"b\"\nc"));
        assert_eq!(s.get("BROKEN"), None);
        assert_eq!(s.0.len(), 2);
    }

    #[test]
    fn holes_are_filled_as_printf_does() {
        use TokenNumber::{Float, Int};
        assert_eq!(fill("%d sec", &[Int(30)]), "30 sec");
        assert_eq!(fill("%d to %d", &[Int(4), Float(9.7)]), "4 to 9");
        assert_eq!(fill("%.1f to %.2f", &[Float(1.25), Int(2)]), "1.2 to 2.00");
        assert_eq!(fill("%2$d of %1$d", &[Int(1), Int(2)]), "2 of 1");
        assert_eq!(fill("100%% for %d", &[Int(3)]), "100% for 3");
        // Nothing to fill it with, or a shape it doesn't know: left as written.
        assert_eq!(fill("%d and %d", &[Int(1)]), "1 and %d");
        assert_eq!(fill("%s is 5%", &[Int(1)]), "%s is 5%");
    }
}
