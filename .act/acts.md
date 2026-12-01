# Acts

- [x] `act01` rbang: run Rust scripts with embedded cargo manifest #status/closed
  - [x] `act06` Align rbang directives and CLI with jbang reference #status/closed
  - [x] `act05` Verify with example script using a crate dependency #status/closed
  - [x] `act04` Self-build rbang.rs with dev_autoupdate dev-test dev-autoformat #status/closed
  - [x] `act03` Build script in cached cargo project keyed by content hash and run it #status/closed
  - [x] `act02` Parse ---cargo frontmatter and //DEPS lines into a Cargo manifest #status/closed
- [x] `act07` Local exe next to the script, refreshed on every rebuild #status/closed
- [x] `act08` Strip debuginfo in rustc self-build to match Cargo release size #status/closed
- [x] `act09` --version shows the full build version for every way of building #status/closed
- [x] `act10` UTC version times, mtime for uncommitted edits, builder id after + #status/closed
- [x] `act11` --about with version parts, commit details, builder, build user and OS, paths #status/closed
- [x] `act12` Version and rebuild cover all inputs; --about shows last commit that changed an input #status/closed
- [x] `act13` Let scoopix install rbang scripts (prerequisites for scoopix act59/act61) #status/closed
  - [x] `act18` Accept MSYS /d/... paths for scripts and -O on Windows #status/closed
  - [x] `act17` RBANG_BUILDER env names the builder in SCRIPT_VERSION and --about #status/closed
  - [x] `act16` export exe -O <file>: one-shot untracked copy of the built binary #status/closed
  - [x] `act15` info tools reports inputs (script, //SOURCES, //FILES expanded) #status/closed
  - [x] `act14` info tools reports version (script version without +builder) #status/closed
- [x] `act19` Readme covers export exe, --about, version scheme, SCRIPT_* values, scoopix install #status/closed
- [x] `act20` Readme: build rbang yourself (curl + rustc, or git clone) #status/closed
- [x] `act21` Rust toolchain: friendly missing-Rust message, //RUST version header, rustc/cargo versions in --about #status/closed
  - [x] `act25` Builds record rustc and cargo versions (SCRIPT_BUILD_RUSTC, SCRIPT_BUILD_CARGO); --about shows them #status/closed
  - [x] `act24` //RUST <ver>+ requires at least that rustc (checked, rust-version in Cargo.toml); //RUST <ver> pins the toolchain via RUSTUP_TOOLCHAIN #status/closed
  - [x] `act23` Missing cargo/rustc: say how to install Rust (rustup) instead of 'cannot run cargo' #status/closed
  - [x] `act22` Readme: say 'needs Rust (rustup)', no cargo talk #status/closed
- [x] `act26` Add //ICON directive embedding an SVG or .ico as the Windows exe icon #status/closed
- [ ] `act27` Write Medium-style articles introducing rbang #status/open

## Authors
- actor01 Local/User #actor/actor01

## Events

### act01
- 2026-11-28T20:12:23+02 #actor/actor01 created title="rbang: run Rust scripts with embedded cargo manifest"
- 2026-11-28T20:14:15+02 #actor/actor01 closed reason="rbang works: rbang <script.rs> args"

### act02
- 2026-11-28T20:12:23+02 #actor/actor01 created title="Parse ---cargo frontmatter and //DEPS lines into a Cargo manifest"
- 2026-11-28T20:12:23+02 #actor/actor01 moved parent="act01"
- 2026-11-28T20:14:14+02 #actor/actor01 closed reason="parse_script handles ---cargo frontmatter (line-preserving) and //DEPS; manifest() merges into one [dependencies]; tests pass"

### act03
- 2026-11-28T20:12:23+02 #actor/actor01 created title="Build script in cached cargo project keyed by content hash and run it"
- 2026-11-28T20:12:23+02 #actor/actor01 moved parent="act01"
- 2026-11-28T20:14:15+02 #actor/actor01 closed reason="Cache project per script path, fnv1a content stamp; first run 11s, cached 0.12s; exit code propagated"

### act04
- 2026-11-28T20:12:23+02 #actor/actor01 created title="Self-build rbang.rs with dev_autoupdate dev-test dev-autoformat"
- 2026-11-28T20:12:23+02 #actor/actor01 moved parent="act01"
- 2026-11-28T20:14:15+02 #actor/actor01 closed reason="rbang.rs std-only, rustc-built, canonical dev_autoupdate verbatim, --dev-test 9 passed, --dev-autoformat"

### act05
- 2026-11-28T20:12:24+02 #actor/actor01 created title="Verify with example script using a crate dependency"
- 2026-11-28T20:12:24+02 #actor/actor01 moved parent="act01"
- 2026-11-28T20:14:15+02 #actor/actor01 closed reason="examples/hello.rs with anyhow+serde_json runs with args, also after --dev-autoupdate rebuild"

### act06
- 2026-11-28T20:52:51+02 #actor/actor01 created title="Align rbang directives and CLI with jbang reference"
- 2026-11-28T20:52:51+02 #actor/actor01 moved parent="act01"
- 2026-11-28T20:52:52+02 #actor/actor01 closed reason="Comment-only //DEPS name:version, //SOURCES (recursive), //FILES, //DESCRIPTION, //COMPILE_OPTIONS; CLI run/build/edit/export cargo/init/info tools/cache clear + --deps/--sources/--files/--fresh/--verbose/--quiet; script used verbatim as [[bin]] path; 10 tests pass; export builds with plain cargo"

### act07
- 2026-11-30T18:54:04+02 #actor/actor01 created title="Local exe next to the script, refreshed on every rebuild"
- 2026-11-30T18:54:05+02 #actor/actor01 closed reason="rbang build places <script>.exe (or -O path) as hardlink or cross-drive copy, recorded in the cache project; run/build refresh it after rebuilds; running exe moved to .old; deleted outputs forgotten; unit test + manual same-drive and cross-drive checks"

### act08
- 2026-11-30T19:00:06+02 #actor/actor01 created title="Strip debuginfo in rustc self-build to match Cargo release size"
- 2026-11-30T19:00:07+02 #actor/actor01 closed reason="dev_autoupdate rustc gets -C strip=debuginfo; rbang.exe 4.99 MB -> 1.32 MB; also verified rbang build rbang.rs self-replaces via .old"

### act09
- 2026-11-30T19:48:41+02 #actor/actor01 created title="--version shows the full build version for every way of building"
- 2026-11-30T19:48:42+02 #actor/actor01 closed reason="full_version() reads option_env SCRIPT_VERSION; --dev-autoupdate sets SCRIPT_VERSION for its rustc; scoopix writes it into VERSION; all three builds print the same string"

### act10
- 2026-11-30T19:54:26+02 #actor/actor01 created title="UTC version times, mtime for uncommitted edits, builder id after +"
- 2026-11-30T19:54:26+02 #actor/actor01 closed reason="script_version uses %ct in UTC or file mtime when git status reports the script; SCRIPT_VERSION gets +rbang (cargo) or +rustc (dev-autoupdate); matches scoopix +scoopix"

### act11
- 2026-11-30T20:01:08+02 #actor/actor01 created title="--about with version parts, commit details, builder, build user and OS, paths"
- 2026-11-30T20:01:09+02 #actor/actor01 closed reason="rbang --about (also --version --about): version, code time, commit repo/count/branch/id/time/author/subject/body, built by/at/on/by user, source hash, source, binary, cache; builders pass SCRIPT_* variables; scoopix build shows the same"

### act12
- 2026-11-30T20:04:24+02 #actor/actor01 created title="Version and rebuild cover all inputs; --about shows last commit that changed an input"
- 2026-11-30T20:04:24+02 #actor/actor01 closed reason="input_files = script + //SOURCES + //FILES (folders expanded); hash over all (single file = plain sha256, matches scoopix); dirty check and newest mtime over all; stamp uses all input mtimes so a //FILES edit rebuilds; SCRIPT_INPUTS_COMMIT shown as commit last change; tested in a temp repo"

### act13
- 2026-11-30T20:18:46+02 #actor/actor01 created title="Let scoopix install rbang scripts (prerequisites for scoopix act59/act61)"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="all five prerequisites done; scoopix act61 can call rbang info tools and RBANG_BUILDER=scoopix rbang export exe -O <apps>/<name>/<version>/bin/<name>.exe"

### act14
- 2026-11-30T20:18:51+02 #actor/actor01 created title="info tools reports version (script version without +builder)"
- 2026-11-30T20:18:51+02 #actor/actor01 moved parent="act13"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="info tools prints \"version\" = script_version (no +builder); ownurls: 0.1.0-20261130T164222.25.main.g0660e77.h50f3f99f98d5"

### act15
- 2026-11-30T20:18:51+02 #actor/actor01 created title="info tools reports inputs (script, //SOURCES, //FILES expanded)"
- 2026-11-30T20:18:51+02 #actor/actor01 moved parent="act13"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="info tools prints \"inputs\" = input_files: script, //SOURCES, //FILES with folders expanded"

### act16
- 2026-11-30T20:18:51+02 #actor/actor01 created title="export exe -O <file>: one-shot untracked copy of the built binary"
- 2026-11-30T20:18:51+02 #actor/actor01 moved parent="act13"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="rbang export exe -O <file> builds if needed and copies (not links), untracked; unit test proves a later rebuild leaves the copy alone; ownurls exported in 29 s with cached deps"

### act17
- 2026-11-30T20:18:51+02 #actor/actor01 created title="RBANG_BUILDER env names the builder in SCRIPT_VERSION and --about"
- 2026-11-30T20:18:51+02 #actor/actor01 moved parent="act13"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="RBANG_BUILDER replaces +rbang in SCRIPT_VERSION, is part of the build stamp, and --about shows '<builder> (cargo build --release, through rbang)'; ownurls --version ends in +scoopix"

### act18
- 2026-11-30T20:18:51+02 #actor/actor01 created title="Accept MSYS /d/... paths for scripts and -O on Windows"
- 2026-11-30T20:18:51+02 #actor/actor01 moved parent="act13"
- 2026-11-30T20:22:24+02 #actor/actor01 closed reason="native_path converts /d/... to D:/... on Windows when the path doesn't exist as written, for the script and -O; rbang info tools /d/.../ownurls.rs works"

### act19
- 2026-11-30T20:32:19+02 #actor/actor01 created title="Readme covers export exe, --about, version scheme, SCRIPT_* values, scoopix install"
- 2026-11-30T20:32:19+02 #actor/actor01 closed reason="readme: commands (export exe, info tools fields, --version, --about), MSYS paths, Versions and --about section, Install with scoopix, limitations (no rbang test: cargo test via rbang edit, verified; no URL scripts)"

### act20
- 2026-11-30T20:34:18+02 #actor/actor01 created title="Readme: build rbang yourself (curl + rustc, or git clone)"
- 2026-11-30T20:34:18+02 #actor/actor01 closed reason="Both paths verified: curl raw rbang.rs + rustc gives rbang 0.1.0, then rbang build rbang.rs gives 0.1.0-<mtime>.h<hash>+rbang; git clone + rustc + rbang build gives 0.1.0-20261130T183220.24.main.g62fe054.h993cb46c0545+rbang"

### act21
- 2026-11-30T20:35:32+02 #actor/actor01 created title="Rust toolchain: friendly missing-Rust message, //RUST version header, rustc/cargo versions in --about"
- 2026-11-30T20:38:30+02 #actor/actor01 closed reason="all four done"

### act22
- 2026-11-30T20:35:33+02 #actor/actor01 created title="Readme: say 'needs Rust (rustup)', no cargo talk"
- 2026-11-30T20:35:33+02 #actor/actor01 moved parent="act21"
- 2026-11-30T20:38:30+02 #actor/actor01 closed reason="readme: 'It needs Rust (rustup); if Rust is missing, rbang says how to get it.' No cargo talk in the build section"

### act23
- 2026-11-30T20:35:33+02 #actor/actor01 created title="Missing cargo/rustc: say how to install Rust (rustup) instead of 'cannot run cargo'"
- 2026-11-30T20:35:33+02 #actor/actor01 moved parent="act21"
- 2026-11-30T20:38:30+02 #actor/actor01 closed reason="cargo or rustc missing: 'cargo not found: Rust isn't installed. Install it from https://rustup.rs (it brings rustc and cargo), then rerun.' Verified with Rust removed from PATH"

### act24
- 2026-11-30T20:35:33+02 #actor/actor01 created title="//RUST <ver>+ requires at least that rustc (checked, rust-version in Cargo.toml); //RUST <ver> pins the toolchain via RUSTUP_TOOLCHAIN"
- 2026-11-30T20:35:33+02 #actor/actor01 moved parent="act21"
- 2026-11-30T20:38:30+02 #actor/actor01 closed reason="//RUST 1.85+ checks rustc (9.0+ refused with update hint, 1.85+ builds) and writes rust-version = \"1.85\"; //RUST 1.96.0 builds via RUSTUP_TOOLCHAIN; part of the build check"

### act25
- 2026-11-30T20:35:33+02 #actor/actor01 created title="Builds record rustc and cargo versions (SCRIPT_BUILD_RUSTC, SCRIPT_BUILD_CARGO); --about shows them"
- 2026-11-30T20:35:33+02 #actor/actor01 moved parent="act21"
- 2026-11-30T20:38:30+02 #actor/actor01 closed reason="SCRIPT_BUILD_RUSTC/SCRIPT_BUILD_CARGO compiled in; --about shows 'built with rustc 1.96.0 (...)' (plus cargo for cargo builds)"

### act26
- 2026-12-01T11:15:07+02 #actor/actor01 created title="Add //ICON directive embedding an SVG or .ico as the Windows exe icon"
- 2026-12-01T11:15:07+02 #actor/actor01 closed reason="inline SVG or file; helper rbang_icon.rs (resvg) built once in the cache renders 16-256 px and embeds RT_ICON/RT_GROUP_ICON 1 via UpdateResourceW; verified with an extracted icon; test icon_directive_is_a_file_or_inline_svg"

### act27
- 2026-12-01T12:41:35+02 #actor/actor01 created title="Write Medium-style articles introducing rbang"

## Graph

| Relation | From | To |
| --- | --- | --- |
| `contains` | `act01` | `act02` |
| `contains` | `act01` | `act03` |
| `contains` | `act01` | `act04` |
| `contains` | `act01` | `act05` |
| `contains` | `act01` | `act06` |
| `contains` | `act13` | `act14` |
| `contains` | `act13` | `act15` |
| `contains` | `act13` | `act16` |
| `contains` | `act13` | `act17` |
| `contains` | `act13` | `act18` |
| `contains` | `act21` | `act22` |
| `contains` | `act21` | `act23` |
| `contains` | `act21` | `act24` |
| `contains` | `act21` | `act25` |

```mermaid
flowchart LR
  act01["act01 rbang: run Rust scripts with embedded cargo manifest"]
  act02["act02 Parse ---cargo frontmatter and //DEPS lines into a Cargo manifest"]
  act03["act03 Build script in cached cargo project keyed by content hash and run it"]
  act04["act04 Self-build rbang.rs with dev_autoupdate dev-test dev-autoformat"]
  act05["act05 Verify with example script using a crate dependency"]
  act06["act06 Align rbang directives and CLI with jbang reference"]
  act13["act13 Let scoopix install rbang scripts (prerequisites for scoopix act59/act61)"]
  act14["act14 info tools reports version (script version without +builder)"]
  act15["act15 info tools reports inputs (script, //SOURCES, //FILES expanded)"]
  act16["act16 export exe -O <file>: one-shot untracked copy of the built binary"]
  act17["act17 RBANG_BUILDER env names the builder in SCRIPT_VERSION and --about"]
  act18["act18 Accept MSYS /d/... paths for scripts and -O on Windows"]
  act21["act21 Rust toolchain: friendly missing-Rust message, //RUST version header, rustc/cargo versions in --about"]
  act22["act22 Readme: say 'needs Rust (rustup)', no cargo talk"]
  act23["act23 Missing cargo/rustc: say how to install Rust (rustup) instead of 'cannot run cargo'"]
  act24["act24 //RUST <ver>+ requires at least that rustc (checked, rust-version in Cargo.toml); //RUST <ver> pins the toolchain via RUSTUP_TOOLCHAIN"]
  act25["act25 Builds record rustc and cargo versions (SCRIPT_BUILD_RUSTC, SCRIPT_BUILD_CARGO); --about shows them"]
  act01 -->|contains| act02
  act01 -->|contains| act03
  act01 -->|contains| act04
  act01 -->|contains| act05
  act01 -->|contains| act06
  act13 -->|contains| act14
  act13 -->|contains| act15
  act13 -->|contains| act16
  act13 -->|contains| act17
  act13 -->|contains| act18
  act21 -->|contains| act22
  act21 -->|contains| act23
  act21 -->|contains| act24
  act21 -->|contains| act25
```
