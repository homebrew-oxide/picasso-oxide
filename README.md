# picasso-oxide

[![Sponsor](https://img.shields.io/badge/Sponsor-DevYukine-EA4AAA?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/DevYukine)

A shader assembler for the GPU of the Nintendo 3DS (PICA200), a Rust rewrite of [picasso](https://github.com/devkitPro/picasso), for homebrew developers who build shaders on their computer.

[Quick start](#quick-start) · [Library](#use-it-from-a-build-script) · [Differences](#differences-from-picasso)

## Features

| Area | What is there |
|---|---|
| Language | All instructions and directives of picasso 2.7.2, vertex and geometry shaders, several files per program |
| Output | `.shbin` and C header files, byte for byte as picasso writes them |
| Program | `picasso` with the same options, messages and exit codes |
| Library | The `picasso` crate, without `unsafe` code or dependencies |

The language is described in the [picasso manual](https://github.com/devkitPro/picasso/blob/master/Manual.md).

## Install

You need [rustup](https://rustup.rs/). It reads `rust-toolchain.toml` and installs the toolchain that the project names.

```sh
# picasso, into ~/.cargo/bin
cargo install --locked --git https://github.com/homebrew-oxide/picasso-oxide picasso
```

## Quick start

Save this as `tint.v.pica`:

```
.fvec tint
.out position position
.out color color

.proc main
    mov position, v0
    mov color, tint
    end
.end
```

```sh
picasso -o tint.shbin -h tint_shbin.h tint.v.pica   # assemble the shader and write its header
```

## Options

| Option | Use it to |
|---|---|
| `-o`, `--out=<file>` | Name the `.shbin` file |
| `-h`, `--header=<file>` | Write a C header with the uniform registers |
| `-n`, `--no-nop` | Get a warning instead of an inserted padding `nop` |
| `-v`, `--version` | Show the version |

## Use it from a build script

A program can assemble its shaders while Cargo builds it, without a separate tool. Add this to `Cargo.toml`:

```toml
[build-dependencies]
picasso = { git = "https://github.com/homebrew-oxide/picasso-oxide" }
```

This `build.rs` assembles the shader:

```rust,no_run
fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=tint.v.pica");
    let program = picasso::assemble("tint.v.pica", &std::fs::read("tint.v.pica")?)?;
    let out = std::env::var("OUT_DIR")?;
    std::fs::write(format!("{out}/tint.shbin"), program.shbin())?;
    Ok(())
}
```

Include the result with `include_bytes!(concat!(env!("OUT_DIR"), "/tint.shbin"))`.

For a program from several files, such as a vertex and a geometry shader, pass each one to `picasso::Assembler::add_source` and call `finish`.

## Differences from picasso

| Case | Here |
|---|---|
| `-v` | Prints `picasso 2.7.2` and the version of this crate instead of a build date |
| Two `.in` directives on one register | The symbol table keeps the order of the source. picasso leaves this order to its C++ library |
| A `# <line>` marker without a file name | Messages keep the current file name |
| A directory as input | Reports that it cannot open the file |
| An array larger than the uniform space | Fails at once instead of filling memory first |

## Development

```sh
cargo test   # runs the unit and program tests
```

## Built with

- **Rust**, edition 2024, with the standard library only

## Contributing

Issues and pull requests are welcome. Use [Conventional Commits](https://www.conventionalcommits.org). Changes to the output need a comparison with picasso.

## License

MIT, see [LICENSE](LICENSE) and [NOTICE](NOTICE).

## Acknowledgments

picasso was written by fincs. smea reverse engineered the PICA200, and neobrain's nihstro inspired the syntax.
