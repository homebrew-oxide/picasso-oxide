// SPDX-License-Identifier: MIT

#![forbid(unsafe_code)]

mod options;

use std::ffi::OsString;
use std::io::Write;
use std::process::ExitCode;

use options::{Command, Options};
use picasso::{Assembler, Diagnostic};

const VERSION: &str = concat!("picasso 2.7.2 - picasso-oxide ", env!("CARGO_PKG_VERSION"));

fn main() -> ExitCode {
    let mut args = std::env::args_os();
    let program = args.next().unwrap_or_else(|| OsString::from("picasso"));
    let program = program.to_string_lossy();
    match options::parse(args.collect()) {
        Command::Assemble(options) => run(&program, &options),
        Command::Version => {
            println!("{VERSION}");
            ExitCode::SUCCESS
        }
        // picasso exits with success after a bad option.
        Command::Help(complaint) => {
            if let Some(complaint) = complaint {
                eprintln!("picasso: {complaint}");
            }
            usage(&program);
            ExitCode::SUCCESS
        }
    }
}

fn usage(program: &str) {
    eprint!(
        "Usage: {program} [options] files...
Options:
  -o, --out=<file>        Specifies the name of the SHBIN file to generate
  -h, --header=<file>     Specifies the name of the header file to generate
  -n, --no-nop            Disables the automatic insertion of padding NOPs
  -v, --version           Displays version information
"
    );
}

fn run(program: &str, options: &Options) -> ExitCode {
    if options.inputs.is_empty() {
        eprintln!("{program}: no input files are specified");
        usage(program);
        return ExitCode::FAILURE;
    }
    let Some(shbin) = &options.shbin else {
        eprintln!("{program}: no output file is specified");
        usage(program);
        return ExitCode::FAILURE;
    };

    let mut assembler = Assembler::new().auto_nop(!options.no_nop);
    let mut printed = 0;
    let mut print = |diagnostics: &[Diagnostic]| {
        for diagnostic in &diagnostics[printed..] {
            // Nothing is left to do when stderr is gone.
            let _ = std::io::stderr().write_all(&diagnostic.to_bytes());
        }
        printed = diagnostics.len();
    };
    for input in &options.inputs {
        let Ok(source) = std::fs::read(input) else {
            eprintln!("error: cannot open input file: {}", input.to_string_lossy());
            return ExitCode::FAILURE;
        };
        let result = assembler.add_source(input.as_encoded_bytes(), &source);
        print(assembler.diagnostics());
        if result.is_err() {
            return ExitCode::FAILURE;
        }
    }
    let result = assembler.finish();
    print(assembler.diagnostics());
    let Ok(output) = result else {
        return ExitCode::FAILURE;
    };

    if std::fs::write(shbin, output.shbin()).is_err() {
        eprint!("Can't open output file!");
        return ExitCode::FAILURE;
    }
    if let Some(header) = &options.header
        && std::fs::write(header, output.header()).is_err()
    {
        eprintln!("Can't open header file!");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
