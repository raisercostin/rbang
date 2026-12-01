# rbang

**jbang for Rust: run a Rust file whose crate dependencies are declared in `//DEPS` comments.**

The script stays plain, valid Rust. rbang never changes it. It generates a Cargo project whose `[[bin]] path` points at your file, builds it once and caches it. Directives and CLI follow [jbang](https://www.jbang.dev/documentation/jbang/latest/script-directives.html).

```rust
#!/usr/bin/env rbang
//DESCRIPTION greet with json output, helper in a second file
//DEPS anyhow:1 serde_json:1
//SOURCES greet.rs

mod greet;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    println!("{}", serde_json::json!({ "hello": greet::who(&args) }));
    Ok(())
}
```

```bash
rbang examples/hello.rs a b
```

## Directives

They start at column 0, sit in the leading comment block before any code, take space-separated values and can repeat.

| Directive | Meaning |
|---|---|
| `//DEPS name:version[:features] ...` | Crate dependencies. `name` alone = any version. Features go in jbang's classifier slot, comma-separated: `rusqlite:0.43:bundled`, `clap:4:derive,env` |
| `//SOURCES file.rs ...` | Other source files, relative to the script. Their directives are read too, recursively. Declare them in Rust with `mod` as usual |
| `//FILES path ...` | Files or folders the script needs; copied on export |
| `//DESCRIPTION text` | Shown by `info tools` |
| `//COMPILE_OPTIONS ...` | Passed to rustc (`RUSTFLAGS`) |
| `//RUST 1.85+` | Needs Rust 1.85 or newer: checked before building, and written as `rust-version`. `//RUST 1.85` or `//RUST nightly` builds with exactly that rustup toolchain |
| `//ICON <svg ...>...</svg>` or `//ICON app.svg` / `app.ico` | Windows exe icon, shown by Explorer, the taskbar and shortcuts. Inline SVG (repeat `//ICON` to continue it) keeps the script a single file; a file next to the script also works, and counts as an input. SVG is rendered at 16-256 px. rbang embeds it after each build through a helper script it builds once (it needs `resvg`; rbang itself stays std-only). The program can load it as icon resource 1 (`LoadImageW(GetModuleHandleW(null), 1, IMAGE_ICON, ...)`) |

## Commands

```bash
rbang [options] <script.rs> [args...]           # = rbang run
rbang build <script.rs>                         # build, put script.exe next to the script (-O <path> elsewhere)
rbang edit <script.rs>                          # cache Cargo project to open in an IDE (edits the real files)
rbang export exe -O <file> <script.rs>          # build if needed, copy the exe once; later rebuilds leave it alone (installers)
rbang export cargo -O <dir> <script.rs>         # plain Cargo project, files copied unchanged; builds with cargo alone
rbang init <script.rs>                          # new script from template
rbang info tools <script.rs>                    # JSON: version, inputs, deps, sources, files, project, binary
rbang cache clear
rbang --version                                 # full version, e.g. 0.1.0-20261130T175959.15.main.g2721d36.hc167ff8f4a9c+rbang
rbang --about                                   # version parts, commit, builder, build user/OS/time, source, binary
```

Options: `--deps a:1,b:2`, `-s/--sources x.rs,y.rs`, `--files f`, `--fresh`, `--verbose`, `--quiet`.

On Windows, MSYS paths such as `/d/work/x.rs` work for scripts and `-O`.

Cache: `$RBANG_HOME`, else `%LOCALAPPDATA%/rbang` on Windows or `~/.cache/rbang`.

The build itself lives in the cache: Cargo's `target/` holds every build artifact (compiled dependencies, incremental data), not just the exe. `rbang build` puts only the finished exe next to the script, like `rustc foo.rs` does. From then on, every `rbang` run or build that rebuilds the script also replaces that exe, so `./script.exe` matches the `.rs` as of the last rbang call. Running `./script.exe` directly doesn't rebuild: run `rbang script.rs` (or `rbang build`) after editing. The local exe is a hardlink on the same drive and a copy across drives. A running exe on Windows is moved to `script.exe.old` first. Delete the local exe to stop rbang from recreating it.

## Versions and --about

Every build compiles these values in; read them with `option_env!("NAME")`:

| Value | Content |
|---|---|
| `SCRIPT_VERSION` | `<VERSION>-<UTC YYYYMMDDTHHmmss>.<commit count>.<branch>.g<commit>.h<hash>+<builder>`, or `<VERSION>-<UTC mtime>.h<hash>+<builder>` outside git |
| `SCRIPT_SOURCE`, `SCRIPT_REPO` | the script's path; the origin remote without credentials, else the repository folder |
| `SCRIPT_COMMIT_TIME`, `_AUTHOR`, `_SUBJECT`, `_BODY` | the HEAD commit |
| `SCRIPT_INPUTS_COMMIT` | the last commit that changed an input |
| `SCRIPT_BUILD_TIME`, `_OS`, `_USER` | when (UTC), on what, by whom (`user@host`) |
| `SCRIPT_BUILD_RUSTC`, `_CARGO` | the `rustc --version` and `cargo --version` that built it |

- `VERSION` is the script's `const VERSION: &str = "..."`.
- The inputs are the script, its `//SOURCES` and its `//FILES`. The hash covers all of them; for a single-file script it is the file's sha256, as in scoopix. Changing any input rebuilds.
- The time is the HEAD commit's, or the newest input modification time when an input has uncommitted edits, so a later time means newer code.
- After `+` comes the builder: `rbang`, `rustc` (`--dev-autoupdate`) or `scoopix`. A tool building through rbang names itself with `RBANG_BUILDER=<name>`. By SemVer rules the `+` part doesn't count when comparing versions, so the same source has the same version whichever tool built it.
- `rbang --about` prints rbang's own values. A copy-paste `--version`/`--about` block for your scripts is in the Rust scripts practice (`practice-rust-scripts.md`).

## Build rbang yourself

rbang is a single file with no dependencies, so it builds with one command. It needs Rust ([rustup](https://rustup.rs)); if Rust is missing, rbang says how to get it.

```bash
curl -fsSLo rbang.rs https://raw.githubusercontent.com/raisercostin/rbang/main/rbang.rs
rustc --edition 2024 -O -C strip=debuginfo rbang.rs -o rbang      # on Windows: -o rbang.exe
./rbang --version                                                 # rbang 0.1.0 (plain rustc passes no build details)
./rbang build rbang.rs                                            # optional: rebuild itself with the full version
./rbang --version                                                 # rbang 0.1.0-20261130T183337.h993cb46c0545+rbang
```

Then put `rbang` (or `rbang.exe`) in a folder on PATH. A file downloaded with curl isn't in git, so its version is based on the file's time. For commit-based versions, clone instead:

```bash
git clone https://github.com/raisercostin/rbang && cd rbang
rustc --edition 2024 -O -C strip=debuginfo rbang.rs -o rbang && ./rbang build rbang.rs
./rbang --version                                                 # rbang 0.1.0-<time>.<count>.main.g<commit>.h<hash>+rbang
```

To update later: `./rbang --dev-autoupdate --version` in the clone after `git pull`, or `./rbang build rbang.rs`.

## Install with scoopix

```bash
scoopix install main/rbang --approve-rustc-build    # rbang itself
scoopix install ./tool.rs --approve-rustc-build     # a script with //DEPS: scoopix builds it through rbang
tool --version                                      # ...+scoopix
```

## Development

```bash
./rbang --dev-autoupdate examples/hello.rs        # rebuild rbang if rbang.rs changed, then run
./rbang --dev-autoformat --dev-test
scoopix install ./rbang.rs --approve-rustc-build  # put rbang on PATH
```

## Known limitations

- `default-features = false` can't be expressed in `//DEPS`.
- No `rbang test` yet: run a script's tests with `cargo test --manifest-path "$(rbang edit script.rs)/Cargo.toml"`.
- Scripts are local files; jbang-style URLs as the script argument aren't supported.
- jbang directives that are JVM-specific (`//JAVA`, `//RUNTIME_OPTIONS`, `//JAVAAGENT`, `//CDS`, ...) aren't supported.
