//! rbang: jbang for Rust. Run a Rust script whose Cargo dependencies are declared with
//! jbang-style `//DEPS` directives. The script stays plain, valid Rust and is never modified:
//! rbang derives a Cargo project whose `[[bin]] path` is the script itself.
//!
//! Directives follow https://www.jbang.dev/documentation/jbang/latest/script-directives.html:
//! they start at column 0 with `//NAME`, take space-separated values and may repeat.
//! Supported: //DEPS, //SOURCES, //FILES, //DESCRIPTION, //COMPILE_OPTIONS, //RUST, //ICON.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Command};

const VERSION: &str = "0.1.0";

/// Full version shown by --version, from SCRIPT_VERSION: the same version for the same source, plus the
/// builder as SemVer build metadata (`+rbang`, `+rustc` for --dev-autoupdate, `+scoopix`). A plain
/// `rustc rbang.rs` has no SCRIPT_VERSION and shows `VERSION` alone.
fn full_version() -> &'static str {
    option_env!("SCRIPT_VERSION").unwrap_or(VERSION)
}

const USAGE: &str = r#"rbang - jbang for Rust: run Rust scripts with dependencies declared in //DEPS comments

Usage:
  rbang [options] <script.rs> [args...]      Same as `rbang run`
  rbang run [options] <script.rs> [args...]  Build if needed (cached), then run with args
  rbang build [options] <script.rs>          Build and put <script>.exe next to the script (-O <path>
                                             elsewhere); later builds and runs keep it up to date
  rbang edit [options] <script.rs>           Create the cache Cargo project (IDE-openable) and print its dir
  rbang export exe -O <file> [options] <script.rs>
                                             Build if needed and copy the exe to <file> once; unlike
                                             `build -O`, later rebuilds don't touch it (for installers)
  rbang export cargo -O <dir> [options] <script.rs>
                                             Write a plain Cargo project: Cargo.toml + the files, unchanged
  rbang init <script.rs>                     Create a new script from a template
  rbang info tools [options] <script.rs>     Print script info as JSON: deps, sources, files, version
                                             (without +builder), inputs (script, //SOURCES, //FILES)
  rbang cache clear                          Remove the cache
  rbang --version | --about | --help         --about: version details, builder, commit (time, author,
                                             subject, body), source and binary path

Options (as in jbang):
  --deps <name:version,...>                  Extra dependencies (repeatable)
  -s, --sources <file,...>                   Extra source files (repeatable)
  --files <file,...>                         Extra files (repeatable)
  --fresh                                    Force a rebuild
  --verbose                                  Show cargo output
  --quiet                                    Hide rbang's own messages

Script directives (column 0, before code, space-separated, repeatable):
  //DEPS anyhow:1 serde:1:derive             Crate dependencies as name:version[:features] (name alone = any
                                             version; features comma-separated in jbang's classifier slot)
  //SOURCES helper.rs util/mod.rs            Other source files of the script, relative to it; their
                                             directives are read too. Declare them in Rust with `mod`.
  //FILES config.toml templates/             Files the script needs; copied on export
  //DESCRIPTION text                         Shown by info
  //COMPILE_OPTIONS -C target-cpu=native     Passed to rustc (RUSTFLAGS)
  //RUST 1.85+                               Needs Rust 1.85 or newer (checked before building); //RUST 1.85
                                             or //RUST nightly builds with exactly that rustup toolchain
  //ICON <svg viewBox="0 0 32 32">...</svg>  Windows exe icon (Explorer, taskbar, shortcuts): inline SVG
                                             (repeat //ICON to continue it), or a file next to the script:
  //ICON app.svg | //ICON app.ico            .svg is rendered at 16-256 px, .ico is used as is. Embedded
                                             after each build; the program loads it as icon resource 1

Version: the build sets SCRIPT_VERSION; read it with option_env!("SCRIPT_VERSION"). Same scheme as
scoopix: <VERSION>-<UTC YYYYMMDDTHHmmss>.<commit count>.<branch>.g<commit>.h<hash>+rbang, or
<VERSION>-<UTC mtime>.h<hash>+rbang outside git. The inputs are the script, its //SOURCES and //FILES:
the hash (sha256, 12 hex) covers all of them (for a single-file script it is the file's sha256, as in
scoopix), and the time is the HEAD commit's, or the newest input mtime when any input has uncommitted
edits, so a later time means newer code. Changing any input rebuilds. The part after '+' names the
builder (rbang, rustc, scoopix). VERSION is the script's `const VERSION: &str = "..."`.
Also set: SCRIPT_SOURCE, SCRIPT_REPO, SCRIPT_COMMIT_TIME/AUTHOR/SUBJECT/BODY (HEAD), SCRIPT_INPUTS_COMMIT
(last commit that changed an input), SCRIPT_BUILD_USER/OS/TIME. `rbang --about` shows rbang's own.

RBANG_BUILDER=<name> replaces `rbang` after the '+' in SCRIPT_VERSION, for tools such as scoopix that
build through rbang. On Windows, MSYS paths such as /d/work/x.rs are accepted for scripts and -O.

Cache: $RBANG_HOME, else %LOCALAPPDATA%/rbang (Windows) or ~/.cache/rbang. Cargo's target/ stays there;
only the finished exe from `rbang build` sits next to the script (hardlink, or a copy across drives).

Development:
  --dev-autoupdate (--last)                  Rebuild rbang from rbang.rs when newer, then run
  --dev-autoformat                           Format rbang.rs with rustfmt
  --dev-test                                 Compile and run embedded tests
"#;

const TEMPLATE: &str = r#"//DESCRIPTION hello world
//DEPS anyhow:1

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("Hello {}", args.join(" "));
    Ok(())
}
"#;

/// Directives collected from one source file.
#[derive(Debug, Default, PartialEq, Clone)]
pub struct Directives {
    pub deps: Vec<String>,
    pub sources: Vec<String>,
    pub files: Vec<String>,
    pub description: Vec<String>,
    pub compile_options: Vec<String>,
    /// `//RUST 1.85+` (at least) or `//RUST 1.85` / `//RUST nightly` (exactly that toolchain).
    pub rust: Option<String>,
    /// `//ICON` lines: one file path (.svg or .ico), or inline SVG split over several lines.
    pub icon: Vec<String>,
}

impl Directives {
    /// The //ICON file relative to the script, when it is not inline SVG.
    pub fn icon_file(&self) -> Option<String> {
        let text = self.icon.join("\n");
        let text = text.trim();
        (!text.is_empty() && !text.starts_with('<')).then(|| text.to_string())
    }
}

/// Read jbang-style directives: `//NAME values` at column 0 in the leading comment block.
pub fn parse_directives(src: &str) -> Directives {
    let mut d = Directives::default();
    for line in src.lines() {
        let t = line.trim_end();
        if t.is_empty() || t.starts_with("#!") {
            continue;
        }
        if !t.starts_with("//") {
            break; // directives live in the first comment block, before any code
        }
        let Some((name, rest)) = t[2..]
            .split_once(|c: char| c.is_whitespace())
            .or(Some((&t[2..], "")))
        else {
            continue;
        };
        let values = rest.split_whitespace().map(str::to_string);
        match name {
            "DEPS" => d.deps.extend(values),
            "SOURCES" => d.sources.extend(values),
            "FILES" => d.files.extend(values),
            "DESCRIPTION" => d.description.push(rest.trim().to_string()),
            "COMPILE_OPTIONS" => d.compile_options.extend(values),
            "RUST" => d.rust = rest.split_whitespace().next().map(str::to_string),
            "ICON" => d.icon.push(rest.trim().to_string()),
            _ => {}
        }
    }
    d
}

/// `name[:version[:features]]` -> Cargo dependency line. Features use jbang's classifier slot,
/// comma-separated: `rusqlite:0.43:bundled`, `clap:4:derive,env`.
pub fn dep_to_toml(coord: &str) -> Result<String, String> {
    let mut parts = coord.split(':');
    let name = parts.next().unwrap_or("");
    let version = parts.next().unwrap_or("*");
    let features: Vec<&str> = parts
        .next()
        .map(|f| f.split(',').filter(|x| !x.is_empty()).collect())
        .unwrap_or_default();
    let valid = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if !valid(name)
        || version.is_empty()
        || parts.next().is_some()
        || !features.iter().all(|f| valid(f) || f.contains('/'))
    {
        return Err(format!(
            "invalid dependency `{coord}`; expected name:version[:feature,...]"
        ));
    }
    if features.is_empty() {
        return Ok(format!("{name} = \"{version}\""));
    }
    let list = features
        .iter()
        .map(|f| format!("\"{f}\""))
        .collect::<Vec<_>>()
        .join(", ");
    Ok(format!(
        "{name} = {{ version = \"{version}\", features = [{list}] }}"
    ))
}

/// Cargo package names: lowercase alphanumerics, `-` and `_`, starting with a letter.
pub fn package_name(stem: &str) -> String {
    let mut name: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name.insert_str(0, "s_");
    }
    name
}

/// What `//RUST` asks for.
#[derive(Debug, PartialEq)]
pub enum RustReq {
    /// `1.85+`: this rustc or newer.
    AtLeast(String),
    /// `1.85`, `1.85.0`, `stable`, `nightly`: exactly this rustup toolchain.
    Toolchain(String),
}

pub fn rust_req(spec: Option<&str>) -> Option<RustReq> {
    let spec = spec?.trim();
    if spec.is_empty() {
        return None;
    }
    Some(match spec.strip_suffix('+') {
        Some(min) => RustReq::AtLeast(min.to_string()),
        None => RustReq::Toolchain(spec.to_string()),
    })
}

/// `1.85.0` > `1.85` is false, `1.96.0` >= `1.85` is true: numeric parts, missing ones count as 0.
pub fn version_at_least(have: &str, min: &str) -> bool {
    let parts = |v: &str| {
        v.split('.')
            .map(|p| p.parse::<u64>().unwrap_or(0))
            .collect::<Vec<_>>()
    };
    let (h, m) = (parts(have), parts(min));
    for i in 0..h.len().max(m.len()) {
        let (a, b) = (
            h.get(i).copied().unwrap_or(0),
            m.get(i).copied().unwrap_or(0),
        );
        if a != b {
            return a > b;
        }
    }
    true
}

/// `rust-version = "<v>"` in [package] for a numeric `//RUST` (Cargo then reports a too-old rustc itself).
pub fn with_rust_version(manifest: String, req: Option<&RustReq>) -> String {
    let version = match req {
        Some(RustReq::AtLeast(v)) | Some(RustReq::Toolchain(v))
            if v.chars().all(|c| c.is_ascii_digit() || c == '.') =>
        {
            v
        }
        _ => return manifest,
    };
    manifest.replacen(
        "edition = \"2024\"\n",
        &format!("edition = \"2024\"\nrust-version = \"{version}\"\n"),
        1,
    )
}

/// The message when rustc or cargo can't be started.
fn no_rust(tool: &str) -> String {
    format!(
        "{tool} not found: Rust isn't installed. Install it from https://rustup.rs (it brings rustc and cargo), then rerun."
    )
}

/// `rustc --version` (or another tool) for the toolchain `//RUST` selects; empty when it can't run.
fn tool_version(tool: &str, toolchain: Option<&str>) -> String {
    let mut cmd = Command::new(tool);
    cmd.arg("--version");
    if let Some(t) = toolchain {
        cmd.env("RUSTUP_TOOLCHAIN", t);
    }
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub fn manifest(name: &str, deps: &[String], bin_path: &str) -> Result<String, String> {
    let mut out = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[dependencies]\n"
    );
    let mut seen = Vec::new();
    for d in deps {
        let line = dep_to_toml(d)?;
        let key = line.split(' ').next().unwrap().to_string();
        if !seen.contains(&key) {
            seen.push(key);
            out.push_str(&line);
            out.push('\n');
        }
    }
    out.push_str(&format!(
        "\n[[bin]]\nname = \"{name}\"\npath = \"{}\"\n\n[workspace]\n",
        bin_path.replace('\\', "/")
    ));
    Ok(out)
}

// ---------- script version (same scheme as scoopix) ----------

/// SHA-256 (FIPS 180-4), std only: the source hash of the version, as scoopix computes it.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((data.len() as u64).wrapping_mul(8)).to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter().map(|x| format!("{x:08x}")).collect()
}

/// `const VERSION: &str = "x";` of the script (scoopix's srcVersionDetector), else 0.0.0.
fn declared_version(source: &str) -> String {
    source
        .lines()
        .find_map(|l| {
            l.trim_start_matches("pub ")
                .strip_prefix("const VERSION: &str = \"")
                .and_then(|r| r.split('"').next())
        })
        .filter(|v| !v.is_empty())
        .unwrap_or("0.0.0")
        .to_string()
}

/// The `.git` directory of the repository holding `dir`, if any (worktree `.git` files: None).
fn git_dir(dir: &Path) -> Option<PathBuf> {
    let mut d = Some(dir);
    while let Some(x) = d {
        let g = x.join(".git");
        if g.is_dir() {
            return Some(g);
        }
        if g.exists() {
            return None;
        }
        d = x.parent();
    }
    None
}

/// Cheap identity of the checked-out commit, read from .git without running git: changes when HEAD
/// moves (commit, checkout), so a cached binary is rebuilt with the new version.
fn head_key(dir: &Path) -> String {
    let Some(g) = git_dir(dir) else {
        return String::new();
    };
    let head = fs::read_to_string(g.join("HEAD")).unwrap_or_default();
    let commit = match head.trim().strip_prefix("ref: ") {
        Some(r) => fs::read_to_string(g.join(r)).ok().or_else(|| {
            fs::read_to_string(g.join("packed-refs"))
                .ok()
                .and_then(|p| {
                    p.lines()
                        .find(|l| l.ends_with(&format!(" {r}")))
                        .map(|l| l[..l.find(' ').unwrap_or(0)].to_string())
                })
        }),
        None => Some(head.clone()),
    };
    format!("{}|{}", head.trim(), commit.unwrap_or_default().trim())
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
}

/// scoopix's safeVersionPart: runs of other characters become '-', no leading/trailing '-'.
fn safe_version_part(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() || "_.-".contains(c) {
            out.push(c);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let t = out.trim_matches('-');
    if t.is_empty() {
        "unknown".into()
    } else {
        t.to_string()
    }
}

/// UTC `YYYYMMDDTHHMMSS` (scoopix's compactUtcDateTime).
fn compact_utc(t: std::time::SystemTime) -> String {
    let secs = t
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}{m:02}{d:02}T{:02}{:02}{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Everything the build reads, as paths relative to the script folder: the script first, then its
/// //SOURCES and //FILES with folders expanded, sorted.
fn input_files(r: &Resolved) -> Vec<String> {
    fn walk(base: &Path, rel: &str, out: &mut Vec<String>) {
        let path = base.join(rel);
        if path.is_dir() {
            if let Ok(entries) = fs::read_dir(&path) {
                for e in entries.flatten() {
                    walk(
                        base,
                        &format!(
                            "{}/{}",
                            rel.trim_end_matches('/'),
                            e.file_name().to_string_lossy()
                        ),
                        out,
                    );
                }
            }
        } else {
            out.push(rel.to_string());
        }
    }
    let base = r.script.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut rest = Vec::new();
    for rel in r.sources.iter().chain(r.files.iter()) {
        walk(&base, rel, &mut rest);
    }
    rest.sort();
    rest.dedup();
    let script = r
        .script
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    rest.retain(|f| f != &script);
    std::iter::once(script).chain(rest).collect()
}

/// sha256 of the inputs: of the script alone when it has no other inputs (the same hash scoopix
/// computes), else of every input's relative path and content.
fn inputs_hash(base: &Path, inputs: &[String]) -> String {
    if inputs.len() == 1 {
        return sha256_hex(&fs::read(base.join(&inputs[0])).unwrap_or_default());
    }
    let mut all = Vec::new();
    for rel in inputs {
        all.extend_from_slice(rel.as_bytes());
        all.push(0);
        all.extend_from_slice(&fs::read(base.join(rel)).unwrap_or_default());
        all.push(0);
    }
    sha256_hex(&all)
}

/// Newest modification time among the inputs.
fn newest_mtime(base: &Path, inputs: &[String]) -> std::time::SystemTime {
    inputs
        .iter()
        .filter_map(|rel| fs::metadata(base.join(rel)).and_then(|m| m.modified()).ok())
        .max()
        .unwrap_or(std::time::SystemTime::now())
}

/// The script's full version, as scoopix would install it:
/// `<VERSION>-<UTC time>.<commit count>.<branch>.g<commit>.h<sha256[..12]>` in git, else
/// `<VERSION>-<UTC mtime>.h<sha256[..12]>`. VERSION is the script's `const VERSION`. The hash covers
/// every input (script, //SOURCES, //FILES). The time is the HEAD commit's, or the newest input mtime
/// when any input has uncommitted edits, so a later time means newer code.
fn script_version(r: &Resolved) -> String {
    let script = r.script.as_path();
    let bytes = fs::read(script).unwrap_or_default();
    let formal = declared_version(&String::from_utf8_lossy(&bytes));
    let inputs = input_files(r);
    let dir = script
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let full_hash = inputs_hash(dir, &inputs);
    let hash = &full_hash[..12];
    let info = (|| {
        git(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])?;
        let short = git(dir, &["rev-parse", "--short=7", "HEAD"])?;
        let count = git(dir, &["rev-list", "--count", "HEAD"])?;
        let mut status = vec!["status", "--porcelain", "--"];
        status.extend(inputs.iter().map(String::as_str));
        let dirty = git(dir, &status).map_or(false, |s| !s.is_empty());
        let date = if dirty {
            compact_utc(newest_mtime(dir, &inputs))
        } else {
            let secs: u64 = git(dir, &["show", "-s", "--format=%ct", "HEAD"])?
                .parse()
                .ok()?;
            compact_utc(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
        };
        let branch =
            git(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).unwrap_or_else(|| "HEAD".into());
        Some(format!(
            "{date}.{count}.{}.g{short}",
            safe_version_part(&branch)
        ))
    })();
    match info {
        Some(g) => format!("{formal}-{g}.h{hash}"),
        None => format!(
            "{formal}-{}.h{hash}",
            compact_utc(newest_mtime(dir, &inputs))
        ),
    }
}

/// `20261130T175627` -> `2026-11-30T17:56:27Z`; anything else is returned unchanged.
fn iso_utc(compact: &str) -> String {
    if compact.len() != 15 || compact.as_bytes()[8] != b'T' {
        return compact.to_string();
    }
    let c = compact;
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        &c[0..4],
        &c[4..6],
        &c[6..8],
        &c[9..11],
        &c[11..13],
        &c[13..15]
    )
}

/// Splits `<formal>-<time>.<count>.<branch>.g<commit>.h<hash>+<builder>` (or `<formal>-<time>.h<hash>`)
/// into labelled parts; unknown shapes keep only what can be read.
fn version_parts(full: &str) -> Vec<(&'static str, String)> {
    let (core, builder) = full
        .split_once('+')
        .map_or((full, None), |(c, b)| (c, Some(b)));
    let mut parts = Vec::new();
    let (formal, rest) = core.split_once('-').unwrap_or((core, ""));
    parts.push(("version", formal.to_string()));
    let mut fields: Vec<&str> = if rest.is_empty() {
        Vec::new()
    } else {
        rest.split('.').collect()
    };
    if let Some(time) = fields
        .first()
        .filter(|t| t.len() == 15 && t.as_bytes()[8] == b'T')
        .map(|t| t.to_string())
    {
        fields.remove(0);
        let iso = iso_utc(&time);
        parts.push((
            "code time",
            format!("{iso} (HEAD commit time, or newest input file time for uncommitted edits)"),
        ));
    }
    if let Some(h) = fields
        .last()
        .and_then(|f| f.strip_prefix('h'))
        .map(str::to_string)
    {
        fields.pop();
        if let Some(g) = fields
            .last()
            .and_then(|f| f.strip_prefix('g'))
            .map(str::to_string)
        {
            fields.pop();
            if fields.len() >= 2 {
                parts.push(("commit count", fields[0].to_string()));
                parts.push(("commit branch", fields[1..].join(".")));
            }
            parts.push(("commit id", g));
        }
        parts.push((
            "source hash",
            format!("{h} (sha256 of the script, first 12 hex)"),
        ));
    }
    parts.push((
        "built by",
        match builder {
            Some("rbang") => "rbang (cargo build --release)".into(),
            Some("rustc") => "rustc (rbang --dev-autoupdate)".into(),
            Some("scoopix") => "scoopix (rustc)".into(),
            Some(other) => other.to_string(),
            None => "plain rustc or cargo (no SCRIPT_VERSION)".into(),
        },
    ));
    parts
}

/// `rbang --about`: the version split into readable parts, the commit it was built from, and where this
/// binary and its source live.
fn about(full: &str) -> String {
    let mut out = format!("rbang {full}\n");
    let mut rows = version_parts(full);
    let mut built_by = rows.pop();
    // Built through rbang by another tool (RBANG_BUILDER): say so, e.g. "scoopix (cargo build --release, through rbang)".
    if let (Some((_, value)), Some(tool)) = (
        built_by.as_mut(),
        option_env!("SCRIPT_BUILD_TOOL").filter(|t| !t.is_empty()),
    ) {
        let name = full.split_once('+').map(|(_, b)| b).unwrap_or_default();
        if name != "rbang" {
            *value = format!("{name} ({tool})");
        }
    }
    let source_hash = rows
        .iter()
        .position(|(l, _)| *l == "source hash")
        .map(|i| rows.remove(i));
    if let Some(repo) = option_env!("SCRIPT_REPO").filter(|r| !r.is_empty()) {
        let at = rows
            .iter()
            .position(|(l, _)| *l == "commit count")
            .unwrap_or(rows.len());
        rows.insert(at, ("commit repo", repo.replace('\\', "/")));
    }
    for (label, value) in [
        ("commit time", option_env!("SCRIPT_COMMIT_TIME")),
        ("commit author", option_env!("SCRIPT_COMMIT_AUTHOR")),
        ("commit subject", option_env!("SCRIPT_COMMIT_SUBJECT")),
    ] {
        if let Some(value) = value.filter(|v| !v.is_empty()) {
            rows.push((label, value.to_string()));
        }
    }
    if let Some(body) = option_env!("SCRIPT_COMMIT_BODY").filter(|b| !b.trim().is_empty()) {
        let indent = format!("\n{:22}", "");
        rows.push((
            "commit body",
            body.trim().lines().collect::<Vec<_>>().join(&indent),
        ));
    }
    // HEAD above is the commit in the version; this is the last commit that changed any input
    // (script, //SOURCES, //FILES).
    if let Some(last) = option_env!("SCRIPT_INPUTS_COMMIT").filter(|v| !v.is_empty()) {
        rows.push(("commit last change", last.to_string()));
    }
    rows.extend(built_by);
    for (label, value) in [
        ("built at", option_env!("SCRIPT_BUILD_TIME").map(iso_utc)),
        (
            "built with",
            Some(
                [
                    option_env!("SCRIPT_BUILD_RUSTC"),
                    option_env!("SCRIPT_BUILD_CARGO"),
                ]
                .into_iter()
                .flatten()
                .filter(|v| !v.is_empty())
                .collect::<Vec<_>>()
                .join("; "),
            ),
        ),
        (
            "built on",
            option_env!("SCRIPT_BUILD_OS").map(str::to_string),
        ),
        (
            "built by user",
            option_env!("SCRIPT_BUILD_USER").map(str::to_string),
        ),
    ] {
        if let Some(value) = value.filter(|v| !v.trim().is_empty()) {
            rows.push((label, value));
        }
    }
    rows.extend(source_hash);
    // SCRIPT_SOURCE is the real script; file!() is whatever path the compiler got (scoopix builds a copy).
    let source = option_env!("SCRIPT_SOURCE")
        .filter(|s| !s.is_empty())
        .map_or_else(|| file!().replace('\\', "/"), str::to_string);
    rows.push(("source", source));
    let exe = env::current_exe()
        .map(|p| plain_path(&p))
        .unwrap_or_else(|e| format!("unknown ({e})"));
    rows.push(("binary", exe));
    rows.push(("cache", plain_path(&cache_root())));
    for (label, value) in rows {
        out.push_str(&format!("  {label:<19} {value}\n"));
    }
    out
}

const COMMIT_VARS: [(&str, &str); 4] = [
    ("SCRIPT_COMMIT_TIME", "%cI"),
    ("SCRIPT_COMMIT_AUTHOR", "%an <%ae>"),
    ("SCRIPT_COMMIT_SUBJECT", "%s"),
    ("SCRIPT_COMMIT_BODY", "%b"),
];

/// Build-time variables for a script, read with option_env!: SCRIPT_VERSION=<version>+<builder>, and in
/// git the HEAD commit's time, author, subject and body. A missing value is returned empty, so a builder
/// clears what it inherited instead of leaking another script's commit.
/// `https://user:token@host/x.git` -> `https://host/x.git`, so a token never ends up inside a binary.
fn strip_url_credentials(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => {
            let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
            let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
            if path.is_empty() {
                format!("{scheme}://{host}")
            } else {
                format!("{scheme}://{host}/{path}")
            }
        }
        None => url.to_string(),
    }
}

fn build_env(r: &Resolved, builder: &str) -> Vec<(&'static str, String)> {
    let script = r.script.as_path();
    // A tool building through rbang (scoopix) names itself; the tool line keeps that cargo did the work.
    let tool = (builder == "rbang").then(|| "cargo build --release, through rbang".to_string());
    let toolchain = match rust_req(r.directives.rust.as_deref()) {
        Some(RustReq::Toolchain(t)) => Some(t),
        _ => None,
    };
    let rustc = tool_version("rustc", toolchain.as_deref());
    let cargo = if tool.is_some() {
        tool_version("cargo", toolchain.as_deref())
    } else {
        String::new()
    };
    let builder = match env::var("RBANG_BUILDER") {
        Ok(name) if builder == "rbang" && !name.trim().is_empty() => safe_version_part(name.trim()),
        _ => builder.to_string(),
    };
    let dir = script
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let in_git = git(dir, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_some();
    let mut vars = vec![
        ("SCRIPT_VERSION", format!("{}+{builder}", script_version(r))),
        ("SCRIPT_SOURCE", plain_path(script)),
        ("SCRIPT_BUILD_TOOL", tool.unwrap_or_default()),
        ("SCRIPT_BUILD_RUSTC", rustc),
        ("SCRIPT_BUILD_CARGO", cargo),
    ];
    // The origin remote without credentials, else the repository folder.
    let repo = if in_git {
        git(dir, &["config", "--get", "remote.origin.url"])
            .map(|url| strip_url_credentials(&url))
            .or_else(|| git(dir, &["rev-parse", "--show-toplevel"]))
    } else {
        None
    };
    vars.push(("SCRIPT_REPO", repo.unwrap_or_default()));
    // HEAD is the commit in the version; this is the last commit that changed any input.
    let last_change = if in_git {
        let mut log = vec!["log", "-1", "--format=%h %cI %s", "--"];
        let inputs = input_files(r);
        log.extend(inputs.iter().map(String::as_str));
        git(dir, &log)
    } else {
        None
    };
    vars.push(("SCRIPT_INPUTS_COMMIT", last_change.unwrap_or_default()));
    for (name, format) in COMMIT_VARS {
        let value = if in_git {
            git(dir, &["show", "-s", &format!("--format={format}"), "HEAD"])
        } else {
            None
        };
        vars.push((name, value.unwrap_or_default()));
    }
    let var = |names: &[&str]| {
        names
            .iter()
            .find_map(|n| env::var(n).ok())
            .unwrap_or_default()
    };
    let (user, host) = (
        var(&["USER", "USERNAME"]),
        var(&["HOSTNAME", "COMPUTERNAME"]),
    );
    vars.push((
        "SCRIPT_BUILD_USER",
        if host.is_empty() {
            user
        } else {
            format!("{user}@{host}")
        },
    ));
    vars.push((
        "SCRIPT_BUILD_OS",
        format!("{} {}", env::consts::OS, env::consts::ARCH),
    ));
    vars.push((
        "SCRIPT_BUILD_TIME",
        compact_utc(std::time::SystemTime::now()),
    ));
    vars
}

/// The //ICON helper (see `embed_icon`): renders SVG to 16-256 px icons, or reads an .ico, and writes them
/// into an exe as RT_ICON + RT_GROUP_ICON resource 1 with UpdateResourceW.
const ICON_TOOL: &str = r####"//DESCRIPTION rbang helper: embed an //ICON (.svg or .ico) as the icon of a Windows exe
//DEPS resvg:0.45

use std::fs;

const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];

/// One icon image: its directory fields and its bytes (a DIB or a PNG).
struct Image {
    width: u8,
    height: u8,
    colors: u8,
    planes: u16,
    bits: u16,
    data: Vec<u8>,
}

/// Premultiplied RGBA (tiny-skia) -> a 32-bit bottom-up DIB with an empty AND mask, as icons store it.
fn dib(rgba: &[u8], n: u32) -> Vec<u8> {
    let n = n as usize;
    let mask_row = n.div_ceil(32) * 4;
    let mut out = Vec::with_capacity(40 + n * n * 4 + mask_row * n);
    out.extend(40u32.to_le_bytes());
    out.extend((n as i32).to_le_bytes());
    out.extend((2 * n as i32).to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend(0u32.to_le_bytes());
    out.extend(((n * n * 4 + mask_row * n) as u32).to_le_bytes());
    out.extend([0u8; 16]);
    for y in (0..n).rev() {
        for x in 0..n {
            let i = (y * n + x) * 4;
            let a = rgba[i + 3] as u32;
            let c = |v: u8| if a == 0 { 0 } else { ((v as u32 * 255 + a / 2) / a).min(255) as u8 };
            out.extend([c(rgba[i + 2]), c(rgba[i + 1]), c(rgba[i]), a as u8]);
        }
    }
    out.extend(vec![0u8; mask_row * n]);
    out
}

fn render_svg(data: &[u8]) -> Result<Vec<Image>, String> {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(data, &usvg::Options::default()).map_err(|e| format!("SVG: {e}"))?;
    let (w, h) = (tree.size().width(), tree.size().height());
    SIZES
        .iter()
        .map(|&n| {
            let mut pixmap = tiny_skia::Pixmap::new(n, n).ok_or("cannot allocate the icon")?;
            let scale = n as f32 / w.max(h);
            let (dx, dy) = ((n as f32 - w * scale) / 2.0, (n as f32 - h * scale) / 2.0);
            resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy), &mut pixmap.as_mut());
            let side = if n >= 256 { 0 } else { n as u8 };
            Ok(Image { width: side, height: side, colors: 0, planes: 1, bits: 32, data: dib(pixmap.data(), n) })
        })
        .collect()
}

fn read_ico(data: &[u8]) -> Result<Vec<Image>, String> {
    let u16_at = |i: usize| u16::from_le_bytes([data[i], data[i + 1]]);
    let u32_at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    if data.len() < 6 || u16_at(0) != 0 || u16_at(2) != 1 {
        return Err("not an .ico file".into());
    }
    (0..u16_at(4) as usize)
        .map(|k| {
            let e = 6 + k * 16;
            if data.len() < e + 16 {
                return Err("truncated .ico directory".to_string());
            }
            let (size, offset) = (u32_at(e + 8) as usize, u32_at(e + 12) as usize);
            let bytes = data.get(offset..offset + size).ok_or("truncated .ico image")?;
            Ok(Image { width: data[e], height: data[e + 1], colors: data[e + 2], planes: u16_at(e + 4), bits: u16_at(e + 6), data: bytes.to_vec() })
        })
        .collect()
}

/// GRPICONDIR: the images of icon group 1, pointing at RT_ICON resources 1..=n.
fn group(images: &[Image]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((images.len() as u16).to_le_bytes());
    for (k, im) in images.iter().enumerate() {
        out.extend([im.width, im.height, im.colors, 0]);
        out.extend(im.planes.to_le_bytes());
        out.extend(im.bits.to_le_bytes());
        out.extend((im.data.len() as u32).to_le_bytes());
        out.extend((k as u16 + 1).to_le_bytes());
    }
    out
}

#[cfg(windows)]
fn embed(exe: &str, images: &[Image]) -> Result<(), String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn BeginUpdateResourceW(file: *const u16, delete_existing: i32) -> isize;
        fn UpdateResourceW(update: isize, kind: usize, name: usize, lang: u16, data: *const u8, size: u32) -> i32;
        fn EndUpdateResourceW(update: isize, discard: i32) -> i32;
    }
    const RT_ICON: usize = 3;
    const RT_GROUP_ICON: usize = 14;
    let wide: Vec<u16> = exe.encode_utf16().chain([0]).collect();
    let err = |what: &str| format!("{what} failed for {exe}: {}", std::io::Error::last_os_error());
    unsafe {
        let h = BeginUpdateResourceW(wide.as_ptr(), 0);
        if h == 0 {
            return Err(err("BeginUpdateResourceW"));
        }
        let groupdir = group(images);
        let mut ok = true;
        for (k, im) in images.iter().enumerate() {
            ok &= UpdateResourceW(h, RT_ICON, k + 1, 0, im.data.as_ptr(), im.data.len() as u32) != 0;
        }
        ok &= UpdateResourceW(h, RT_GROUP_ICON, 1, 0, groupdir.as_ptr(), groupdir.len() as u32) != 0;
        if !ok {
            let e = err("UpdateResourceW");
            EndUpdateResourceW(h, 1);
            return Err(e);
        }
        if EndUpdateResourceW(h, 0) == 0 {
            return Err(err("EndUpdateResourceW"));
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn embed(_exe: &str, _images: &[Image]) -> Result<(), String> {
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [icon, exe] = args.as_slice() else {
        eprintln!("usage: rbang_icon <icon.svg|icon.ico> <program.exe>");
        std::process::exit(2);
    };
    let result = fs::read(icon)
        .map_err(|e| format!("read {icon}: {e}"))
        .and_then(|data| if icon.to_lowercase().ends_with(".ico") { read_ico(&data) } else { render_svg(&data) })
        .and_then(|images| embed(exe, &images));
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
"####;

/// FNV-1a 64-bit: stable across runs and Rust versions (std's hasher is not).
pub fn fnv1a(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ *b as u64).wrapping_mul(0x100000001b3)
    })
}

fn cache_root() -> PathBuf {
    if let Some(home) = env::var_os("RBANG_HOME") {
        return PathBuf::from(home);
    }
    if cfg!(windows) {
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("rbang");
        }
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(home).join(".cache").join("rbang")
}

fn exe_name(stem: &str) -> String {
    format!("{stem}{}", if cfg!(windows) { ".exe" } else { "" })
}

fn plain_path(p: &Path) -> String {
    let abs = fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    abs.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('\\', "/")
}

fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_list(v: &[String]) -> String {
    format!(
        "[{}]",
        v.iter().map(|s| json_str(s)).collect::<Vec<_>>().join(",")
    )
}

#[derive(Default)]
struct Options {
    deps: Vec<String>,
    sources: Vec<String>,
    files: Vec<String>,
    fresh: bool,
    verbose: bool,
    quiet: bool,
    output: Option<PathBuf>,
}

/// The script plus everything it pulls in through //SOURCES (recursively) and CLI options.
struct Resolved {
    script: PathBuf,
    name: String,
    directives: Directives,
    /// Main script first, then sources; paths relative to the script directory as written.
    sources: Vec<String>,
    files: Vec<String>,
    /// Concatenated content of all sources, for the rebuild stamp.
    content: String,
}

fn resolve(script: &Path, opts: &Options) -> Result<Resolved, String> {
    let base = script.parent().map(Path::to_path_buf).unwrap_or_default();
    let main = fs::read_to_string(script).map_err(|e| format!("read {}: {e}", script.display()))?;
    let mut all = parse_directives(&main);
    let mut content = main;
    all.deps.extend(opts.deps.iter().cloned());
    all.files.extend(opts.files.iter().cloned());
    let mut queue: Vec<String> = all
        .sources
        .drain(..)
        .chain(opts.sources.iter().cloned())
        .collect();
    let mut sources = Vec::new();
    while let Some(rel) = queue.pop() {
        if sources.contains(&rel) {
            continue;
        }
        let text =
            fs::read_to_string(base.join(&rel)).map_err(|e| format!("//SOURCES {rel}: {e}"))?;
        let d = parse_directives(&text);
        all.deps.extend(d.deps);
        all.files.extend(d.files);
        all.compile_options.extend(d.compile_options);
        if all.rust.is_none() {
            all.rust = d.rust;
        }
        queue.extend(d.sources);
        content.push_str(&text);
        sources.push(rel);
    }
    sources.sort();
    if let Some(icon) = all.icon_file() {
        if !all.files.contains(&icon) {
            all.files.push(icon);
        }
    }
    let name = package_name(
        script
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("script"),
    );
    let files = all.files.clone();
    Ok(Resolved {
        script: script.to_path_buf(),
        name,
        directives: all,
        sources,
        files,
        content,
    })
}

struct RbangApp {
    cache: PathBuf,
}

impl RbangApp {
    fn project_dir(&self, r: &Resolved) -> PathBuf {
        self.cache.join("projects").join(format!(
            "{}-{:016x}",
            r.name,
            fnv1a(plain_path(&r.script).as_bytes())
        ))
    }

    /// Cache project: Cargo.toml only; `[[bin]] path` is the real script, so `mod` files resolve
    /// next to it and an IDE opening this project edits the original files.
    fn edit(&self, r: &Resolved) -> Result<(PathBuf, String), String> {
        let project = self.project_dir(r);
        let manifest = with_rust_version(
            manifest(&r.name, &r.directives.deps, &plain_path(&r.script))?,
            rust_req(r.directives.rust.as_deref()).as_ref(),
        );
        fs::create_dir_all(&project).map_err(|e| format!("create {}: {e}", project.display()))?;
        if fs::read_to_string(project.join("Cargo.toml"))
            .ok()
            .as_deref()
            != Some(manifest.as_str())
        {
            fs::write(project.join("Cargo.toml"), &manifest).map_err(|e| e.to_string())?;
        }
        Ok((project, manifest))
    }

    /// Builds when needed, then refreshes every local exe placed by `rbang build`.
    fn build(&self, r: &Resolved, opts: &Options) -> Result<PathBuf, String> {
        let binary = self.build_cached(r, opts)?;
        self.refresh_outputs(&self.project_dir(r), &binary, opts)?;
        Ok(binary)
    }

    /// `rbang build`: place the exe at `dst` and remember it, so later rebuilds replace it too.
    fn add_output(
        &self,
        r: &Resolved,
        binary: &Path,
        dst: &Path,
        opts: &Options,
    ) -> Result<PathBuf, String> {
        let dst = std::path::absolute(dst).map_err(|e| e.to_string())?;
        let project = self.project_dir(r);
        let mut outputs = read_outputs(&project);
        let stamp = fs::read_to_string(project.join("built.hash")).unwrap_or_default();
        if !dst.is_file() || !outputs.iter().any(|(s, p)| p == &dst && s == &stamp) {
            let how = place_binary(binary, &dst)?;
            if !opts.quiet {
                eprintln!("[rbang] {how} {}", dst.display());
            }
        }
        outputs.retain(|(_, p)| p != &dst);
        outputs.push((stamp, dst.clone()));
        write_outputs(&project, &outputs)?;
        Ok(dst)
    }

    /// Replace each recorded local exe that is older than the cached binary. A deleted one is forgotten.
    fn refresh_outputs(&self, project: &Path, binary: &Path, opts: &Options) -> Result<(), String> {
        let outputs = read_outputs(project);
        if outputs.is_empty() {
            return Ok(());
        }
        let stamp = fs::read_to_string(project.join("built.hash")).unwrap_or_default();
        let mut kept = Vec::new();
        for (old, path) in outputs {
            if !path.is_file() {
                continue;
            }
            if old != stamp {
                let how = place_binary(binary, &path)?;
                if !opts.quiet {
                    eprintln!("[rbang] {how} {}", path.display());
                }
            }
            kept.push((stamp.clone(), path));
        }
        write_outputs(project, &kept)
    }

    fn build_cached(&self, r: &Resolved, opts: &Options) -> Result<PathBuf, String> {
        let (project, manifest) = self.edit(r)?;
        let binary = project
            .join("target")
            .join("release")
            .join(exe_name(&r.name));
        let stamp_path = project.join("built.hash");
        let flags = r.directives.compile_options.join(" ");
        // The commit (read from .git, no git process) and the mtime are in the stamp: the version
        // compiled into the binary changes with them.
        let dir = r
            .script
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mtime = input_files(r)
            .iter()
            .map(|rel| {
                fs::metadata(dir.join(rel))
                    .and_then(|m| m.modified())
                    .map(compact_utc)
                    .unwrap_or_default()
            })
            .collect::<Vec<_>>()
            .join(",");
        let stamp = format!(
            "{:016x}",
            fnv1a(
                format!(
                    "{VERSION}\n{manifest}\n{flags}\n{}\n{mtime}\n{}\n{}",
                    head_key(dir),
                    r.content,
                    // The builder name is compiled in: a different RBANG_BUILDER is a different build.
                    format!(
                        "{}\n{}",
                        env::var("RBANG_BUILDER").unwrap_or_default(),
                        r.directives.rust.as_deref().unwrap_or("")
                    )
                )
                .as_bytes()
            )
        );
        if !opts.fresh
            && binary.is_file()
            && fs::read_to_string(&stamp_path).ok().as_deref() == Some(stamp.as_str())
        {
            return Ok(binary);
        }
        let mut cmd = Command::new("cargo");
        cmd.args(["build", "--release", "--manifest-path"])
            .arg(project.join("Cargo.toml"));
        match rust_req(r.directives.rust.as_deref()) {
            Some(RustReq::AtLeast(min)) => {
                let have = tool_version("rustc", None);
                if have.is_empty() {
                    return Err(no_rust("rustc"));
                }
                let number = have.split_whitespace().nth(1).unwrap_or("0");
                if !version_at_least(number, &min) {
                    return Err(format!(
                        "{} needs Rust {min} or newer (//RUST {min}+); this is {have}. Update with: rustup update",
                        r.script.display()
                    ));
                }
            }
            Some(RustReq::Toolchain(t)) => {
                if Command::new("rustup").arg("--version").output().is_err() {
                    return Err(format!(
                        "//RUST {t} builds with exactly that toolchain, which needs rustup (https://rustup.rs). For '{t} or newer' write //RUST {t}+"
                    ));
                }
                cmd.env("RUSTUP_TOOLCHAIN", &t);
            }
            None => {}
        }
        if !opts.verbose {
            cmd.arg("--quiet");
        }
        if !flags.is_empty() {
            cmd.env("RUSTFLAGS", &flags);
        }
        cmd.envs(build_env(r, "rbang"));
        if !opts.quiet {
            eprintln!("[rbang] Building {}", r.script.display());
        }
        let status = cmd.status().map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                no_rust("cargo")
            } else {
                format!("cannot run cargo: {e}")
            }
        })?;
        if !status.success() {
            return Err(format!(
                "cargo build failed ({status}); project: {}",
                project.display()
            ));
        }
        if !r.directives.icon.is_empty() {
            match self.embed_icon(r, &project, &binary, opts) {
                Ok(()) if !opts.quiet && cfg!(windows) => eprintln!("[rbang] Embedded //ICON"),
                Ok(()) => {}
                Err(e) => eprintln!("[rbang] warning: //ICON not embedded: {e}"),
            }
        }
        fs::write(&stamp_path, stamp).map_err(|e| e.to_string())?;
        Ok(binary)
    }

    /// Embed the script's //ICON into the freshly built exe (Windows only; exes elsewhere have no icon).
    /// Rendering SVG needs resvg, so the work is done by ICON_TOOL, a helper script rbang builds once
    /// like any other script; rbang itself stays std-only.
    fn embed_icon(&self, r: &Resolved, project: &Path, binary: &Path, opts: &Options) -> Result<(), String> {
        if !cfg!(windows) {
            return Ok(());
        }
        let source = match r.directives.icon_file() {
            Some(rel) => r.script.parent().unwrap_or(Path::new(".")).join(rel),
            None => {
                let svg = project.join("icon.svg");
                fs::write(&svg, r.directives.icon.join("\n")).map_err(|e| e.to_string())?;
                svg
            }
        };
        let tools = self.cache.join("tools");
        fs::create_dir_all(&tools).map_err(|e| format!("create {}: {e}", tools.display()))?;
        let tool = tools.join("rbang_icon.rs");
        if fs::read_to_string(&tool).ok().as_deref() != Some(ICON_TOOL) {
            fs::write(&tool, ICON_TOOL).map_err(|e| e.to_string())?;
        }
        let tool_opts = Options { quiet: opts.quiet, verbose: opts.verbose, ..Default::default() };
        let exe = self.build_cached(&resolve(&tool, &tool_opts)?, &tool_opts)?;
        let out = Command::new(&exe)
            .arg(&source)
            .arg(binary)
            .output()
            .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
        }
        Ok(())
    }

    /// `export cargo`: Cargo.toml next to unchanged copies of the script, its sources and files.
    fn export(&self, r: &Resolved, dir: &Path) -> Result<PathBuf, String> {
        let base = r.script.parent().map(Path::to_path_buf).unwrap_or_default();
        let file = r
            .script
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("main.rs")
            .to_string();
        let mut copy = vec![file.clone()];
        copy.extend(r.sources.iter().cloned());
        copy.extend(r.files.iter().cloned());
        for rel in &copy {
            copy_tree(&base.join(rel), &dir.join(rel))?;
        }
        let manifest = with_rust_version(
            manifest(&r.name, &r.directives.deps, &file)?,
            rust_req(r.directives.rust.as_deref()).as_ref(),
        );
        fs::write(dir.join("Cargo.toml"), manifest).map_err(|e| e.to_string())?;
        Ok(dir.to_path_buf())
    }

    fn info(&self, r: &Resolved) -> String {
        let project = self.project_dir(r);
        format!(
            "{{\n  \"script\": {},\n  \"version\": {},\n  \"inputs\": {},\n  \"description\": {},\n  \"dependencies\": {},\n  \"sources\": {},\n  \"files\": {},\n  \"compile_options\": {},\n  \"project\": {},\n  \"binary\": {}\n}}",
            json_str(&plain_path(&r.script)),
            json_str(&script_version(r)),
            json_list(&input_files(r)),
            json_str(&r.directives.description.join(" ")),
            json_list(&r.directives.deps),
            json_list(&r.sources),
            json_list(&r.files),
            json_list(&r.directives.compile_options),
            json_str(&project.to_string_lossy()),
            json_str(
                &project
                    .join("target/release")
                    .join(exe_name(&r.name))
                    .to_string_lossy()
            ),
        )
    }
}

/// `export exe`: a plain copy (never a hardlink into the cache) that rbang does not record, so a
/// later rebuild never rewrites it. Returns the destination path.
fn export_exe(binary: &Path, dst: &Path) -> Result<String, String> {
    if let Some(dir) = dst.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    fs::copy(binary, dst)
        .map_err(|e| format!("copy {} -> {}: {e}", binary.display(), dst.display()))?;
    Ok(plain_path(dst))
}

/// Local exes placed by `rbang build`, as `<build stamp>\t<absolute path>` lines in the cache project.
fn read_outputs(project: &Path) -> Vec<(String, PathBuf)> {
    fs::read_to_string(project.join("outputs.txt"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            line.split_once('\t')
                .map(|(s, p)| (s.to_string(), PathBuf::from(p)))
        })
        .collect()
}

fn write_outputs(project: &Path, outputs: &[(String, PathBuf)]) -> Result<(), String> {
    let text: String = outputs
        .iter()
        .map(|(s, p)| format!("{s}\t{}\n", p.display()))
        .collect();
    fs::write(project.join("outputs.txt"), text).map_err(|e| e.to_string())
}

/// Put `binary` at `dst`: a hardlink when on the same drive, else a copy. A running exe on Windows
/// can't be deleted but can be renamed, so an old one is moved to `<dst>.old` first.
fn place_binary(binary: &Path, dst: &Path) -> Result<&'static str, String> {
    if let Some(dir) = dst.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    let existed = dst.exists();
    if existed && fs::remove_file(dst).is_err() {
        let aside = PathBuf::from(format!("{}.old", dst.display()));
        let _ = fs::remove_file(&aside);
        fs::rename(dst, &aside).map_err(|e| format!("replace {}: {e}", dst.display()))?;
    }
    if fs::hard_link(binary, dst).is_ok() {
        return Ok(if existed {
            "Updated (hardlink)"
        } else {
            "Created (hardlink)"
        });
    }
    fs::copy(binary, dst)
        .map_err(|e| format!("copy {} -> {}: {e}", binary.display(), dst.display()))?;
    Ok(if existed {
        "Updated (copy)"
    } else {
        "Created (copy)"
    })
}

/// Copy a file or a directory recursively; refuse to overwrite different content.
fn copy_tree(src: &Path, dst: &Path) -> Result<(), String> {
    if src.is_dir() {
        for e in fs::read_dir(src).map_err(|e| format!("{}: {e}", src.display()))? {
            let e = e.map_err(|e| e.to_string())?;
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
        return Ok(());
    }
    let data = fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
    if dst.exists() && fs::read(dst).ok().as_deref() != Some(data.as_slice()) {
        return Err(format!(
            "{} exists with different content; refusing to overwrite",
            dst.display()
        ));
    }
    if let Some(p) = dst.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    fs::write(dst, data).map_err(|e| e.to_string())
}

fn dev_flags(args: &mut Vec<String>) -> io::Result<Option<i32>> {
    let here = env::current_dir()?;
    let source = here.join("rbang.rs");
    let mut code = None;
    if args.iter().any(|a| a == "--dev-autoformat") {
        args.retain(|a| a != "--dev-autoformat");
        let s = Command::new("rustfmt")
            .args(["--edition", "2024"])
            .arg(&source)
            .status()?;
        code = Some(s.code().unwrap_or(1));
    }
    if args.iter().any(|a| a == "--dev-test") {
        args.retain(|a| a != "--dev-test");
        let test_exe = here.join(exe_name("rbang_test"));
        let built = Command::new("rustc")
            .args(["--edition", "2024", "--test"])
            .arg(&source)
            .arg("-o")
            .arg(&test_exe)
            .status()?;
        if !built.success() {
            return Ok(Some(built.code().unwrap_or(1)));
        }
        let s = Command::new(&test_exe).status()?;
        let _ = fs::remove_file(&test_exe);
        code = Some(s.code().unwrap_or(1));
    }
    Ok(code)
}

/// On Windows, an MSYS path `/d/work/x.rs` (Git Bash with MSYS_NO_PATHCONV=1 passes it unconverted)
/// becomes `D:/work/x.rs`; a path that exists as written, and every path elsewhere, is kept.
fn native_path(arg: &str) -> PathBuf {
    let b = arg.as_bytes();
    let msys = cfg!(windows)
        && b.len() >= 2
        && b[0] == b'/'
        && b[1].is_ascii_alphabetic()
        && (b.len() == 2 || b[2] == b'/');
    if msys && !Path::new(arg).exists() {
        return PathBuf::from(format!(
            "{}:/{}",
            (b[1] as char).to_ascii_uppercase(),
            arg.get(3..).unwrap_or("")
        ));
    }
    PathBuf::from(arg)
}

/// Parse options up to the script path; returns (options, script, script args).
fn parse_options(args: &[String]) -> Result<(Options, Option<PathBuf>, Vec<String>), String> {
    let mut o = Options::default();
    let mut i = 0;
    let list = |v: &str| {
        v.split(',')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    while i < args.len() {
        let a = args[i].as_str();
        let mut value = || -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or(format!("{a} needs a value"))
        };
        match a {
            "--deps" => o.deps.extend(list(&value()?)),
            "-s" | "--sources" => o.sources.extend(list(&value()?)),
            "--files" => o.files.extend(list(&value()?)),
            "-O" | "--output" => o.output = Some(native_path(&value()?)),
            "--fresh" => o.fresh = true,
            "--verbose" => o.verbose = true,
            "--quiet" => o.quiet = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}; see rbang --help")),
            _ => return Ok((o, Some(native_path(a)), args[i + 1..].to_vec())),
        }
        i += 1;
    }
    Ok((o, None, Vec::new()))
}

fn run() -> Result<i32, String> {
    let mut args = env::args().skip(1).collect::<Vec<_>>();
    if args
        .iter()
        .any(|a| a == "--dev-autoupdate" || a == "--last")
        && env::var_os("SCRIPT_VERSION").is_none()
    {
        // The rustc that dev_autoupdate starts inherits this, so a self-build carries the same full
        // version as a `rbang build rbang.rs` or scoopix build. Set before any thread exists.
        if let Ok(r) = resolve(Path::new("rbang.rs"), &Options::default()) {
            for (name, value) in build_env(&r, "rustc") {
                unsafe { env::set_var(name, value) };
            }
        }
    }
    if let Some(code) =
        dev_autoupdate::handle(&mut args, "rbang.rs", "rbang").map_err(|e| e.to_string())?
    {
        return Ok(code);
    }
    let lead = args.iter().take_while(|a| a.starts_with("--dev-")).count();
    let mut dev: Vec<String> = args.drain(..lead).collect();
    if let Some(code) = dev_flags(&mut dev).map_err(|e| e.to_string())? {
        if args.is_empty() {
            return Ok(code);
        }
    }
    if let Some(unknown) = dev.first() {
        return Err(format!("unknown option {unknown}"));
    }

    let app = RbangApp {
        cache: cache_root(),
    };
    let first = args.first().map(String::as_str);
    match first {
        None => {
            eprint!("{USAGE}");
            return Ok(2);
        }
        Some("--version" | "-V" | "--about") => {
            // `--version --about` (either order) shows the details: --about adds to --version.
            if args
                .iter()
                .take_while(|a| a.starts_with('-'))
                .any(|a| a == "--about")
            {
                print!("{}", about(full_version()));
            } else {
                println!("rbang {}", full_version());
            }
            return Ok(0);
        }
        Some("--help" | "-h") => {
            print!("{USAGE}");
            return Ok(0);
        }
        Some("cache") => {
            if args.get(1).map(String::as_str) != Some("clear") {
                return Err("usage: rbang cache clear".into());
            }
            let _ = fs::remove_dir_all(&app.cache);
            println!("[rbang] Cache cleared: {}", app.cache.display());
            return Ok(0);
        }
        Some("init") => {
            let path = args.get(1).ok_or("usage: rbang init <script.rs>")?;
            if Path::new(path).exists() {
                return Err(format!("{path} already exists"));
            }
            fs::write(path, TEMPLATE).map_err(|e| e.to_string())?;
            println!("[rbang] File initialized. You can now run it with 'rbang {path}'");
            return Ok(0);
        }
        _ => {}
    }

    let (command, rest) = match first {
        Some(c @ ("run" | "build" | "edit")) => (c.to_string(), &args[1..]),
        Some("export") => match args.get(1).map(String::as_str) {
            Some("cargo") => ("export".to_string(), &args[2..]),
            Some("exe") => ("export-exe".to_string(), &args[2..]),
            _ => return Err("usage: rbang export exe|cargo -O <path> <script.rs>".into()),
        },
        Some("info") => {
            if args.get(1).map(String::as_str) != Some("tools") {
                return Err("usage: rbang info tools <script.rs>".into());
            }
            ("info".to_string(), &args[2..])
        }
        _ => ("run".to_string(), &args[..]),
    };
    let (opts, script, script_args) = parse_options(rest)?;
    let script = script.ok_or("missing <script.rs>")?;
    let r = resolve(&script, &opts)?;
    match command.as_str() {
        "build" => {
            let binary = app.build(&r, &opts)?;
            let stem = r
                .script
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&r.name)
                .to_string();
            let dst = opts
                .output
                .clone()
                .unwrap_or_else(|| r.script.with_file_name(exe_name(&stem)));
            println!("{}", app.add_output(&r, &binary, &dst, &opts)?.display());
            Ok(0)
        }
        "edit" => {
            println!("{}", app.edit(&r)?.0.display());
            Ok(0)
        }
        "export-exe" => {
            let dst = opts.output.clone().ok_or("export exe needs -O <file>")?;
            let binary = app.build(&r, &opts)?;
            println!("{}", export_exe(&binary, &dst)?);
            Ok(0)
        }
        "export" => {
            let dir = opts.output.clone().ok_or("export cargo needs -O <dir>")?;
            println!("[rbang] Exported to {}", app.export(&r, &dir)?.display());
            Ok(0)
        }
        "info" => {
            println!("{}", app.info(&r));
            Ok(0)
        }
        _ => {
            let binary = app.build(&r, &opts)?;
            let status = Command::new(&binary)
                .args(&script_args)
                .status()
                .map_err(|e| format!("run {}: {e}", binary.display()))?;
            Ok(status.code().unwrap_or(1))
        }
    }
}

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(e) => {
            eprintln!("[rbang] {e}");
            process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "#!/usr/bin/env rbang\n//DESCRIPTION demo script\n//DEPS anyhow:1 serde_json:1.0\n//DEPS regex\n//SOURCES helper.rs\n//FILES data.txt\n\nfn main() {}\n//DEPS ignored:9\n";

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(&vec![b'a'; 1000]),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }

    #[test]
    fn version_parts_follow_scoopix() {
        assert_eq!(
            declared_version("//x\nconst VERSION: &str = \"1.2.3\";\n"),
            "1.2.3"
        );
        assert_eq!(declared_version("fn main(){}"), "0.0.0");
        assert_eq!(safe_version_part("feature/x y"), "feature-x-y");
        assert_eq!(
            compact_utc(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)),
            "20231114T221320"
        );
    }

    #[test]
    fn parses_jbang_directives_in_leading_comment_block() {
        let d = parse_directives(SAMPLE);
        assert_eq!(d.deps, vec!["anyhow:1", "serde_json:1.0", "regex"]);
        assert_eq!(d.sources, vec!["helper.rs"]);
        assert_eq!(d.files, vec!["data.txt"]);
        assert_eq!(d.description, vec!["demo script"]);
    }

    #[test]
    fn directives_need_column_zero() {
        assert!(
            parse_directives("  //DEPS a:1\nfn main(){}\n")
                .deps
                .is_empty()
        );
        assert!(parse_directives("// DEPS a:1\n").deps.is_empty());
    }

    #[test]
    fn dependency_coordinates() {
        assert_eq!(dep_to_toml("anyhow:1").unwrap(), "anyhow = \"1\"");
        assert_eq!(dep_to_toml("regex").unwrap(), "regex = \"*\"");
        assert_eq!(
            dep_to_toml("rusqlite:0.43:bundled").unwrap(),
            "rusqlite = { version = \"0.43\", features = [\"bundled\"] }"
        );
        assert_eq!(
            dep_to_toml("clap:4:derive,env").unwrap(),
            "clap = { version = \"4\", features = [\"derive\", \"env\"] }"
        );
        assert!(dep_to_toml("a:1:x:y").is_err());
        assert!(dep_to_toml("bad name:1").is_err());
    }

    #[test]
    fn icon_directive_is_a_file_or_inline_svg() {
        let file = parse_directives("//ICON app.svg\nfn main(){}");
        assert_eq!(file.icon_file().as_deref(), Some("app.svg"));
        let inline = parse_directives("//ICON <svg viewBox=\"0 0 8 8\">\n//ICON <circle r=\"4\"/></svg>\nfn main(){}");
        assert_eq!(inline.icon.len(), 2);
        assert_eq!(inline.icon_file(), None);
        assert!(ICON_TOOL.starts_with("//DESCRIPTION") && ICON_TOOL.contains("//DEPS resvg"));
    }

    #[test]
    fn rust_directive_selects_minimum_or_toolchain() {
        assert_eq!(
            parse_directives("//RUST 1.85+\nfn main(){}")
                .rust
                .as_deref(),
            Some("1.85+")
        );
        assert_eq!(
            rust_req(Some("1.85+")),
            Some(RustReq::AtLeast("1.85".into()))
        );
        assert_eq!(
            rust_req(Some("nightly")),
            Some(RustReq::Toolchain("nightly".into()))
        );
        assert_eq!(rust_req(None), None);
        assert!(version_at_least("1.96.0", "1.85"));
        assert!(version_at_least("1.85.0", "1.85"));
        assert!(!version_at_least("1.80.1", "1.85"));
        let m = manifest("demo", &[], "demo.rs").unwrap();
        assert!(
            with_rust_version(m.clone(), Some(&RustReq::AtLeast("1.85".into())))
                .contains("edition = \"2024\"\nrust-version = \"1.85\"\n")
        );
        assert_eq!(
            with_rust_version(m.clone(), Some(&RustReq::Toolchain("nightly".into()))),
            m
        );
    }

    #[test]
    fn manifest_points_bin_at_script_and_dedups() {
        let m = manifest(
            "demo",
            &["anyhow:1".into(), "anyhow:1".into(), "regex".into()],
            r"D:\x\demo.rs",
        )
        .unwrap();
        assert_eq!(m.matches("anyhow").count(), 1);
        assert!(m.contains("[dependencies]\nanyhow = \"1\"\nregex = \"*\"\n"));
        assert!(m.contains("[[bin]]\nname = \"demo\"\npath = \"D:/x/demo.rs\""));
    }

    #[test]
    fn resolve_follows_sources_recursively_and_export_copies_unchanged() {
        let base = env::temp_dir().join(format!("rbang-test-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("util")).unwrap();
        fs::write(
            base.join("main.rs"),
            "//SOURCES util/a.rs\n//DEPS anyhow:1\nmod util { pub mod a; }\nfn main(){}\n",
        )
        .unwrap();
        fs::write(
            base.join("util/a.rs"),
            "//SOURCES util/b.rs\n//DEPS regex:1\n//FILES data.txt\n",
        )
        .unwrap();
        fs::write(base.join("util/b.rs"), "//DEPS anyhow:1\n").unwrap();
        fs::write(base.join("data.txt"), "x").unwrap();
        let opts = Options {
            deps: vec!["log:0.4".into()],
            ..Default::default()
        };
        let r = resolve(&base.join("main.rs"), &opts).unwrap();
        assert_eq!(r.sources, vec!["util/a.rs", "util/b.rs"]);
        assert_eq!(
            r.directives.deps,
            vec!["anyhow:1", "log:0.4", "regex:1", "anyhow:1"]
        );
        assert_eq!(r.files, vec!["data.txt"]);
        assert_eq!(
            input_files(&r),
            vec!["main.rs", "data.txt", "util/a.rs", "util/b.rs"]
        );
        let before = inputs_hash(&base, &input_files(&r));
        fs::write(base.join("data.txt"), "y").unwrap();
        assert_ne!(
            inputs_hash(&base, &input_files(&r)),
            before,
            "a //FILES change changes the source hash"
        );
        fs::write(base.join("data.txt"), "x").unwrap();
        let single = inputs_hash(&base, &["util/b.rs".to_string()]);
        assert_eq!(
            single,
            sha256_hex(b"//DEPS anyhow:1\n"),
            "a single input hashes like scoopix"
        );
        let app = RbangApp {
            cache: base.join("cache"),
        };
        let out = app.export(&r, &base.join("out")).unwrap();
        assert_eq!(
            fs::read_to_string(out.join("util/a.rs")).unwrap(),
            fs::read_to_string(base.join("util/a.rs")).unwrap()
        );
        assert!(out.join("data.txt").is_file());
        let cargo = fs::read_to_string(out.join("Cargo.toml")).unwrap();
        assert!(
            cargo.contains("path = \"main.rs\"")
                && cargo.contains("regex = \"1\"")
                && cargo.contains("log = \"0.4\"")
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn options_stop_at_script() {
        let a: Vec<String> = ["--deps", "a:1,b:2", "--fresh", "s.rs", "--fresh", "x"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let (o, s, rest) = parse_options(&a).unwrap();
        assert_eq!(o.deps, vec!["a:1", "b:2"]);
        assert!(o.fresh);
        assert_eq!(s, Some(PathBuf::from("s.rs")));
        assert_eq!(rest, vec!["--fresh", "x"]);
    }

    #[test]
    fn local_exe_is_placed_replaced_and_recorded() {
        let base = env::temp_dir().join(format!("rbang-local-exe-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("cache")).unwrap();
        let (v1, v2, dst) = (
            base.join("cache/v1"),
            base.join("cache/v2"),
            base.join("out/tool.exe"),
        );
        fs::write(&v1, "one").unwrap();
        fs::write(&v2, "two").unwrap();
        assert!(place_binary(&v1, &dst).unwrap().starts_with("Created"));
        assert_eq!(fs::read_to_string(&dst).unwrap(), "one");
        assert!(place_binary(&v2, &dst).unwrap().starts_with("Updated"));
        assert_eq!(fs::read_to_string(&dst).unwrap(), "two");
        assert_eq!(
            fs::read_to_string(&v1).unwrap(),
            "one",
            "replacing must not write through a hardlink"
        );
        let project = base.join("cache");
        write_outputs(
            &project,
            &[
                ("s1".into(), dst.clone()),
                ("s1".into(), base.join("gone.exe")),
            ],
        )
        .unwrap();
        fs::write(project.join("built.hash"), "s2").unwrap();
        RbangApp {
            cache: base.clone(),
        }
        .refresh_outputs(
            &project,
            &v1,
            &Options {
                quiet: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&dst).unwrap(),
            "one",
            "a newer build replaces the local exe"
        );
        assert_eq!(
            read_outputs(&project),
            vec![("s2".to_string(), dst.clone())],
            "deleted outputs are forgotten"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn msys_paths_become_windows_paths() {
        if cfg!(windows) {
            assert_eq!(native_path("/d/home/x.rs"), PathBuf::from("D:/home/x.rs"));
            assert_eq!(
                native_path("/q/no-such-dir/x.rs"),
                PathBuf::from("Q:/no-such-dir/x.rs")
            );
        }
        assert_eq!(native_path("rel/x.rs"), PathBuf::from("rel/x.rs"));
        assert_eq!(
            native_path("/dev-null-not-a-drive"),
            PathBuf::from("/dev-null-not-a-drive")
        );
    }

    #[test]
    fn export_exe_copies_without_linking() {
        let base = env::temp_dir().join(format!("rbang-export-exe-{}", process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        fs::write(base.join("bin"), "v1").unwrap();
        export_exe(&base.join("bin"), &base.join("apps/1.0/bin/tool.exe")).unwrap();
        fs::write(base.join("bin"), "v2").unwrap();
        assert_eq!(
            fs::read_to_string(base.join("apps/1.0/bin/tool.exe")).unwrap(),
            "v1",
            "export is a copy, not a link"
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn repo_urls_lose_credentials() {
        assert_eq!(
            strip_url_credentials("https://u:tok@github.com/a/b.git"),
            "https://github.com/a/b.git"
        );
        assert_eq!(
            strip_url_credentials("https://github.com/a/b.git"),
            "https://github.com/a/b.git"
        );
        assert_eq!(
            strip_url_credentials("git@github.com:a/b.git"),
            "git@github.com:a/b.git"
        );
    }

    #[test]
    fn version_parts_are_labelled() {
        let parts = version_parts("0.1.0-20261130T175324.10.main.g8e2a38c.h2447dbc96953+scoopix");
        let get = |k: &str| {
            parts
                .iter()
                .find(|(l, _)| *l == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_default()
        };
        assert_eq!(get("version"), "0.1.0");
        assert!(get("code time").starts_with("2026-11-30T17:53:24Z"));
        assert_eq!(get("commit count"), "10");
        assert_eq!(get("commit branch"), "main");
        assert_eq!(get("commit id"), "8e2a38c");
        assert!(get("source hash").starts_with("2447dbc96953"));
        assert!(get("built by").starts_with("scoopix"));
        let plain = version_parts("0.1.0");
        assert_eq!(
            plain.len(),
            2,
            "a bare version has only version and builder"
        );
        let outside_git = version_parts("0.1.0-20261130T175324.h2447dbc96953+rbang");
        assert!(outside_git.iter().any(|(l, _)| *l == "source hash"));
        assert!(!outside_git.iter().any(|(l, _)| *l == "commit id"));
    }

    #[test]
    fn package_names_and_hash() {
        assert_eq!(package_name("My Script.v2"), "my_script_v2");
        assert_eq!(package_name("2fast"), "s_2fast");
        assert_eq!(fnv1a(b"a"), 0xaf63dc4c8601ec8c);
    }
}

mod dev_autoupdate {
    use std::env;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::process::{self, Command, ExitStatus};
    use std::thread;
    use std::time::Duration;

    fn executable_name(binary_stem: &str) -> String {
        format!("{binary_stem}{}", if cfg!(windows) { ".exe" } else { "" })
    }

    fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
        let before = args.len();
        args.retain(|arg| arg != flag);
        args.len() != before
    }

    fn take_option(args: &mut Vec<String>, flag: &str) -> io::Result<Option<String>> {
        let Some(index) = args.iter().position(|arg| arg == flag) else {
            return Ok(None);
        };
        if index + 1 >= args.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{flag} requires a value"),
            ));
        }
        args.remove(index);
        Ok(Some(args.remove(index)))
    }

    fn remove_with_retry(path: &Path) -> io::Result<()> {
        for attempt in 0..50 {
            match fs::remove_file(path) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) if attempt == 49 => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
        unreachable!()
    }

    fn copy_with_retry(source: &Path, target: &Path) -> io::Result<()> {
        for attempt in 0..50 {
            match fs::copy(source, target) {
                Ok(_) => return Ok(()),
                Err(error) if attempt == 49 => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(100)),
            }
        }
        unreachable!()
    }

    fn source_and_target(
        exe: &Path,
        project: &Path,
        source_file: &str,
        binary_stem: &str,
    ) -> Option<(PathBuf, PathBuf)> {
        let project_source = project.join(source_file);
        let project_target = project.join(executable_name(binary_stem));

        // An installed executable follows the selected project's source.
        if exe != project_target && project_source.is_file() {
            return Some((project_source, project_target));
        }

        // A local executable follows source adjacent to itself.
        let adjacent_source = exe.with_file_name(source_file);
        adjacent_source
            .is_file()
            .then_some((adjacent_source, exe.to_path_buf()))
    }

    fn maybe_dev_autoupdate(
        args: &mut Vec<String>,
        source_file: &str,
        binary_stem: &str,
    ) -> io::Result<Option<ExitStatus>> {
        let autoupdate = take_flag(args, "--dev-autoupdate");
        let last = take_flag(args, "--last");
        if !autoupdate && !last {
            return Ok(None);
        }

        let exe = env::current_exe()?;
        let project = env::current_dir()?;
        let Some((source, target)) = source_and_target(&exe, &project, source_file, binary_stem)
        else {
            return Ok(None);
        };
        if source == target {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing to compile over the source file",
            ));
        }

        let stale = !target.exists()
            || fs::metadata(&source)?.modified()? > fs::metadata(&target)?.modified()?;
        if !stale && target == exe {
            return Ok(None);
        }

        let staged = target.with_file_name(format!(
            "{binary_stem}.next.{}{}",
            process::id(),
            if cfg!(windows) { ".exe" } else { "" }
        ));
        if stale {
            let compiled = Command::new("rustc")
                .args(["--edition", "2024", "-O", "-C", "strip=debuginfo"])
                .arg(&source)
                .arg("-o")
                .arg(&staged)
                .status()?;
            if !compiled.success() {
                remove_with_retry(&staged)?;
                return Err(io::Error::other(format!(
                    "rustc failed with status {compiled}"
                )));
            }
        }

        if stale && target != exe {
            copy_with_retry(&staged, &target)?;
            remove_with_retry(&staged)?;
        }
        let command = if stale && target == exe {
            &staged
        } else {
            &target
        };
        let status = Command::new(command).args(&*args).status()?;

        // The staged process performs replacement only after the requested command exits.
        if stale && target == exe {
            Command::new(&staged)
                .arg("--savepoint")
                .arg(&target)
                .spawn()?;
        }
        Ok(Some(status))
    }

    fn savepoint(target: PathBuf) -> io::Result<()> {
        let staged = env::current_exe()?;
        copy_with_retry(&staged, &target)?;
        Command::new(&target)
            .arg("--cleanup")
            .arg(&staged)
            .arg("--replacement-complete")
            .spawn()?;
        Ok(())
    }

    pub fn handle(
        args: &mut Vec<String>,
        source_file: &str,
        binary_stem: &str,
    ) -> io::Result<Option<i32>> {
        if let Some(target) = take_option(args, "--savepoint")? {
            savepoint(PathBuf::from(target))?;
            return Ok(Some(0));
        }
        if let Some(staged) = take_option(args, "--cleanup")? {
            remove_with_retry(Path::new(&staged))?;
        }
        if take_flag(args, "--replacement-complete") {
            return Ok(Some(0));
        }
        if let Some(status) = maybe_dev_autoupdate(args, source_file, binary_stem)? {
            return Ok(Some(status.code().unwrap_or(1)));
        }
        Ok(None)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn root(name: &str) -> PathBuf {
            env::temp_dir().join(format!(
                "dev-autoupdate-{name}-{}-{}",
                process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ))
        }

        #[test]
        fn consumes_all_update_aliases() {
            let mut args = ["--last", "list", "--dev-autoupdate", "--last"]
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>();
            assert!(take_flag(&mut args, "--dev-autoupdate"));
            assert!(take_flag(&mut args, "--last"));
            assert_eq!(args, ["list"]);
        }

        #[test]
        fn installed_binary_prefers_project_source() -> io::Result<()> {
            let root = root("project-source");
            let project = root.join("project");
            let installed = root.join("installed").join(executable_name("tool"));
            fs::create_dir_all(installed.parent().unwrap())?;
            fs::create_dir_all(&project)?;
            fs::write(installed.with_file_name("tool.rs"), "packaged")?;
            fs::write(project.join("tool.rs"), "project")?;
            assert_eq!(
                source_and_target(&installed, &project, "tool.rs", "tool"),
                Some((
                    project.join("tool.rs"),
                    project.join(executable_name("tool"))
                ))
            );
            fs::remove_dir_all(root)
        }

        #[test]
        fn local_binary_uses_adjacent_source() -> io::Result<()> {
            let root = root("adjacent-source");
            fs::create_dir_all(&root)?;
            let executable = root.join(executable_name("tool"));
            fs::write(root.join("tool.rs"), "source")?;
            assert_eq!(
                source_and_target(&executable, &root, "tool.rs", "tool"),
                Some((root.join("tool.rs"), executable))
            );
            fs::remove_dir_all(root)
        }
    }
}
