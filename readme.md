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

## Commands

```bash
rbang [options] <script.rs> [args...]           # = rbang run
rbang build <script.rs>                         # build only, print binary path
rbang edit <script.rs>                          # cache Cargo project to open in an IDE (edits the real files)
rbang export cargo -O <dir> <script.rs>         # plain Cargo project, files copied unchanged; builds with cargo alone
rbang init <script.rs>                          # new script from template
rbang info tools <script.rs>                    # JSON: deps, sources, files, project, binary
rbang cache clear
```

Options: `--deps a:1,b:2`, `-s/--sources x.rs,y.rs`, `--files f`, `--fresh`, `--verbose`, `--quiet`.

Cache: `$RBANG_HOME`, else `%LOCALAPPDATA%/rbang` on Windows or `~/.cache/rbang`.

## Development

```bash
./rbang --dev-autoupdate examples/hello.rs        # rebuild rbang if rbang.rs changed, then run
./rbang --dev-autoformat --dev-test
scoopix install ./rbang.rs --approve-rustc-build  # put rbang on PATH
```

## Known limitations

- `default-features = false` can't be expressed in `//DEPS`.
- jbang directives that are JVM-specific (`//JAVA`, `//RUNTIME_OPTIONS`, `//JAVAAGENT`, `//CDS`, ...) aren't supported.
