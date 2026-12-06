//! Builds the web UI (`ui/`, React + Vite) and embeds its files in forge, so the binary needs
//! nothing beside it to run. Node is needed only to build: without it, an existing `ui/dist`
//! is used, else a placeholder page saying how to build the UI.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ui = root.join("ui");
    let dist = ui.join("dist");
    for p in ["src", "index.html", "package.json", "vite.config.ts", "tsconfig.json"] {
        println!("cargo:rerun-if-changed=ui/{p}");
    }
    println!("cargo:rerun-if-env-changed=FORGE_SKIP_UI_BUILD");

    if ui.join("package.json").exists() && std::env::var_os("FORGE_SKIP_UI_BUILD").is_none() {
        build_ui(&ui, &dist);
    }

    let mut files = Vec::new();
    if dist.join("index.html").exists() {
        collect(&dist, &dist, &mut files);
    }
    let mut out = String::from("pub static FILES: &[(&str, &[u8])] = &[\n");
    if files.is_empty() {
        out.push_str(&format!("    (\"index.html\", {:?}.as_bytes()),\n", PLACEHOLDER));
    }
    for (rel, abs) in &files {
        out.push_str(&format!("    ({rel:?}, include_bytes!({abs:?})),\n"));
    }
    out.push_str("];\n");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::write(out_dir.join("ui_files.rs"), out).unwrap();
}

/// `npm install` when `node_modules` is missing, `npm run build` when `dist` is older than
/// the sources. Failures are warnings: the last good `dist` (or the placeholder) is used.
fn build_ui(ui: &Path, dist: &Path) {
    if !ui.join("node_modules").exists() && !npm(ui, &["install"]) {
        return;
    }
    let built = mtime(&dist.join("index.html"));
    let newest = ["src", "index.html", "package.json", "vite.config.ts", "tsconfig.json"]
        .iter()
        .map(|p| newest(&ui.join(p)))
        .max()
        .flatten();
    if built.is_none() || newest > built {
        npm(ui, &["run", "build"]);
    }
}

fn npm(dir: &Path, args: &[&str]) -> bool {
    // npm is a script on Windows (npm.cmd), which only the shell runs.
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("cmd");
        c.arg("/C").arg("npm");
        c
    } else {
        Command::new("npm")
    };
    match cmd.args(args).current_dir(dir).status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            println!("cargo:warning=forge ui: npm {} failed ({s})", args.join(" "));
            false
        }
        Err(e) => {
            println!("cargo:warning=forge ui: npm not found ({e}); using the UI built last, if any");
            false
        }
    }
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

fn newest(p: &Path) -> Option<SystemTime> {
    if p.is_dir() {
        std::fs::read_dir(p).ok()?.flatten().filter_map(|e| newest(&e.path())).max()
    } else {
        mtime(p)
    }
}

fn collect(base: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(base, &p, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/");
            out.push((rel, p.to_string_lossy().into_owned()));
        }
    }
}

const PLACEHOLDER: &str = r#"<!doctype html><html><body style="background:transparent;font:13px sans-serif">
<div id="note" style="position:fixed;left:12px;bottom:40px;background:#222;color:#ddd;padding:6px 10px;border-radius:4px">
forge's web UI wasn't built: install Node and build forge again.</div>
<script>var r=document.getElementById('note').getBoundingClientRect();
window.ipc&&window.ipc.postMessage(JSON.stringify({t:'hits',rects:[[r.x,r.y,r.width,r.height]]}));</script>
</body></html>"#;
