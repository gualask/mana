//! The dependencies between the modules, as docs/architecture.md states
//! them: what each module of the core may name of the others, and what the
//! apps may name of the core, read from the sources (`crate::…` in the
//! core, `mana_core::…` in the apps), tests left out.

use std::path::{Path, PathBuf};

/// What each module of the core may name of the others: a module, or only
/// an item of one (`live` names `playback::Input` and nothing else of it).
const CORE: &[(&str, &[&str])] = &[
    ("log", &[]),
    ("files", &[]),
    ("adts", &[]),
    ("clock", &[]),
    ("look", &[]),
    ("language", &["files", "log"]),
    ("net", &["language"]),
    ("source", &["net", "clock", "language", "log"]),
    ("playback", &["adts", "language", "log"]),
    ("live", &["playback::Input", "net", "adts", "language", "log"]),
    ("catalog", &["source", "live::playable::Playable", "net", "files", "language", "log"]),
    ("session", &["source", "live", "playback", "net", "clock", "language", "log"]),
];

/// What both apps may name of the core: the session and the catalogue,
/// the shared modules, the decoder's port, and an item of a source chosen
/// among its signals.
const APPS: &[&str] = &[
    "session",
    "catalog",
    "look",
    "clock",
    "language",
    "log",
    "playback::Backend",
    "playback::BackendError",
    "playback::OpenBackend",
    "playback::Formats",
    "playback::VideoCodec",
    "playback::AudioCodec",
    "playback::Settings",
    "playback::FED_AHEAD",
    "source::Selection",
];

/// What one app alone may name besides: the desktop decodes in software,
/// the TV says whether its CPU has the AES instructions.
const APP: &[(&str, &[&str])] =
    &[("desktop", &["playback::ffmpeg::decoder"]), ("tv", &["live::hls::assume_aes_instructions"])];

#[test]
fn each_module_of_the_core_names_only_the_modules_it_may() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut refused = Vec::new();
    for file in rust_files(&src) {
        let relative = file.strip_prefix(&src).unwrap();
        let module = relative.iter().next().unwrap().to_str().unwrap().trim_end_matches(".rs");
        if module == "lib" {
            continue;
        }
        let (_, allowed) = CORE.iter().find(|(name, _)| *name == module).unwrap_or_else(|| panic!("{module} is not in CORE"));
        for path in named(&file, "crate::") {
            if path.split("::").next() != Some(module) && !allows(allowed, &path) {
                refused.push(format!("{}: {path}", relative.display()));
            }
        }
    }
    assert!(refused.is_empty(), "names against docs/architecture.md:\n{}", refused.join("\n"));
}

#[test]
fn the_apps_name_only_what_they_may_of_the_core() {
    let apps = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
    let mut refused = Vec::new();
    for (app, own) in APP {
        let allowed: Vec<&str> = APPS.iter().chain(own.iter()).copied().collect();
        for file in rust_files(&apps.join(app).join("src")) {
            for path in named(&file, "mana_core::") {
                if !allows(&allowed, &path) {
                    refused.push(format!("{}: {path}", file.strip_prefix(&apps).unwrap().display()));
                }
            }
        }
    }
    assert!(refused.is_empty(), "names against docs/architecture.md:\n{}", refused.join("\n"));
}

/// Whether `path` is one of `allowed`, or within one of them.
fn allows(allowed: &[&str], path: &str) -> bool {
    allowed.iter().any(|a| path == *a || path.strip_prefix(a).is_some_and(|rest| rest.starts_with("::")))
}

/// The paths of the core `file` names after `prefix`, a group of a `use`
/// expanded into its paths, outside comments and the tests: the module
/// `tests` closes a file. The macros the crate exports at its root are
/// their modules': `text!` is the language's.
fn named(file: &Path, prefix: &str) -> Vec<String> {
    let source = std::fs::read_to_string(file).unwrap();
    let code = source.split("\nmod tests {").next().unwrap();
    let mut found = Vec::new();
    for line in code.lines() {
        let line = line.split("//").next().unwrap();
        let mut from = 0;
        while let Some(at) = line[from..].find(prefix).map(|at| from + at) {
            from = at + prefix.len();
            let before = line[..at].chars().next_back();
            if before.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            found.extend(paths(&line[from..]).into_iter().map(|path| match path.as_str() {
                "text" => "language".to_string(),
                _ => path,
            }));
        }
    }
    found
}

/// The paths `text` starts with: `a::b`, or each path of a group,
/// `a::{b, c::{self, d}}`.
fn paths(text: &str) -> Vec<String> {
    let identifier = |s: &str| s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len());
    let (mut prefix, mut rest) = (String::new(), text);
    loop {
        if let Some(group) = rest.strip_prefix('{') {
            return parts(group)
                .into_iter()
                .flat_map(|part| match part.trim() {
                    "self" => vec![prefix.trim_end_matches("::").to_string()],
                    part => paths(part).into_iter().map(|path| format!("{prefix}{path}")).collect(),
                })
                .collect();
        }
        let end = identifier(rest);
        prefix.push_str(&rest[..end]);
        match rest[end..].strip_prefix("::") {
            Some(after) => {
                prefix.push_str("::");
                rest = after;
            }
            None => return vec![prefix],
        }
    }
}

/// The comma-separated parts of a group, from after its `{` to its
/// matching `}`, nested groups kept whole.
fn parts(group: &str) -> Vec<&str> {
    let (mut parts, mut depth, mut start) = (Vec::new(), 0usize, 0);
    for (i, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '}' => {
                parts.push(&group[start..i]);
                break;
            }
            ',' if depth == 0 => {
                parts.push(&group[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    parts.into_iter().filter(|part| !part.trim().is_empty()).collect()
}

/// The Rust files under `dir`, but those of the tests.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() && name != "tests" {
            files.extend(rust_files(&path));
        } else if path.extension().is_some_and(|extension| extension == "rs") && name != "tests.rs" {
            files.push(path);
        }
    }
    files.sort();
    files
}
