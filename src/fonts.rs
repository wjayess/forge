//! The editor's fonts: egui's own, plus a system font as a fallback for Korean and Chinese
//! (quest translations). egui ships no CJK glyphs; forge adds none of its own, it borrows one the
//! operating system already has. When none is found those texts show boxes, nothing else changes.
//!
//! Symbols in forge's own text must be ones egui's fonts have (the test below checks every
//! string in the source), so an icon never turns into a box on a machine without the fallback.

use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::egui;

/// The system fonts tried, in order; every one found is added (each covers different scripts).
fn candidates() -> Vec<(PathBuf, u32)> {
    if cfg!(target_os = "macos") {
        let fonts = PathBuf::from("/System/Library/Fonts");
        let unicode = fonts.join("Supplemental/Arial Unicode.ttf");
        // Arial Unicode has Hangul and both kinds of Chinese; the others only if it's missing.
        if unicode.is_file() {
            return vec![(unicode, 0)];
        }
        vec![
            (fonts.join("AppleSDGothicNeo.ttc"), 0),
            (fonts.join("STHeiti Light.ttc"), 0),
        ]
    } else if cfg!(windows) {
        let dir = std::env::var_os("WINDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
            .join("Fonts");
        vec![
            // Korean, Simplified Chinese, Traditional Chinese.
            (dir.join("malgun.ttf"), 0),
            (dir.join("msyh.ttc"), 0),
            (dir.join("msjh.ttc"), 0),
        ]
    } else {
        [
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        ]
        .iter()
        .map(|p| (PathBuf::from(p), 0))
        .collect()
    }
}

/// egui's fonts with the system's CJK fonts appended to both families.
pub fn definitions() -> egui::FontDefinitions {
    let mut fonts = egui::FontDefinitions::default();
    for (i, (path, index)) in candidates().into_iter().enumerate() {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        info!("forge: CJK fallback font {}", path.display());
        let name = format!("forge-cjk-{i}");
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index;
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.clone());
        }
    }
    fonts
}

#[cfg(test)]
mod tests {
    use ab_glyph::Font;
    use bevy_egui::egui;

    /// Every non-ASCII character in a string literal in forge's source is drawn by egui's own
    /// proportional fonts (no box), without any system fallback.
    #[test]
    fn every_symbol_has_a_glyph() {
        let defs = egui::FontDefinitions::default();
        let fonts: Vec<ab_glyph::FontRef> = defs.families[&egui::FontFamily::Proportional]
            .iter()
            .map(|n| {
                let d = &defs.font_data[n];
                ab_glyph::FontRef::try_from_slice_and_index(&d.font, d.index).unwrap()
            })
            .collect();
        let has = |c: char| fonts.iter().any(|f| f.glyph_id(c).0 != 0);
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        let mut files = vec![src.clone()];
        while let Some(p) = files.pop() {
            if p.is_dir() {
                files.extend(std::fs::read_dir(&p).unwrap().flatten().map(|e| e.path()));
                continue;
            }
            if p.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let text = std::fs::read_to_string(&p).unwrap();
            for (n, line) in text.lines().enumerate() {
                let code = line.trim_start();
                if code.starts_with("//") {
                    continue;
                }
                // Inside "…" on this line (comments after code are skipped by the quote count).
                let mut inside = false;
                let mut escaped = false;
                for c in line.chars() {
                    if inside && !escaped && c == '"' {
                        inside = false;
                    } else if !inside && c == '"' {
                        inside = true;
                    } else if inside && !c.is_ascii() && !has(c) {
                        missing.push(format!("{}:{} {c:?} U+{:04X}", p.display(), n + 1, c as u32));
                    }
                    escaped = inside && !escaped && c == '\\';
                }
            }
        }
        assert!(missing.is_empty(), "drawn as boxes:\n{}", missing.join("\n"));
    }
}
