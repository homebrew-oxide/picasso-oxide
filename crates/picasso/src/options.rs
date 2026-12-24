// SPDX-License-Identifier: MIT
//! The command line, read as `getopt_long` of the original reads it.

use std::ffi::{OsStr, OsString};

#[derive(Default)]
pub struct Options {
    pub shbin: Option<OsString>,
    pub header: Option<OsString>,
    pub no_nop: bool,
    pub inputs: Vec<OsString>,
}

pub enum Command {
    Assemble(Options),
    Version,
    /// The usage text, after a complaint about an option.
    Help(Option<String>),
}

const LONG: [(&str, u8); 5] = [
    ("out", b'o'),
    ("header", b'h'),
    ("help", b'?'),
    ("no-nop", b'n'),
    ("version", b'v'),
];

fn takes_value(option: u8) -> bool {
    option == b'o' || option == b'h'
}

/// Applies an option. Returns the command if it ends the reading.
fn apply(options: &mut Options, option: u8, value: Option<OsString>) -> Option<Command> {
    match option {
        b'o' => options.shbin = value,
        b'h' => options.header = value,
        b'n' => options.no_nop = true,
        b'v' => return Some(Command::Version),
        _ => return Some(Command::Help(None)),
    }
    None
}

fn complain(text: String) -> Command {
    Command::Help(Some(text))
}

/// The bytes of `arg` from `start` on. Values are file names, so any bytes.
#[cfg(unix)]
fn tail(arg: &OsStr, start: usize) -> OsString {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    OsString::from_vec(arg.as_bytes()[start..].to_vec())
}

#[cfg(not(unix))]
fn tail(arg: &OsStr, start: usize) -> OsString {
    OsString::from(&arg.to_string_lossy()[start..])
}

pub fn parse(args: Vec<OsString>) -> Command {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let bytes = arg.as_encoded_bytes();
        if bytes == b"--" {
            options.inputs.extend(args.by_ref());
        } else if let Some(long) = bytes.strip_prefix(b"--") {
            let equals = long.iter().position(|&c| c == b'=');
            let name = &long[..equals.unwrap_or(long.len())];
            let shown = String::from_utf8_lossy(name);
            let matches: Vec<_> = LONG
                .iter()
                .filter(|(n, _)| n.as_bytes().starts_with(name))
                .collect();
            let option = match matches[..] {
                [] => {
                    let whole = String::from_utf8_lossy(long);
                    return complain(format!("unrecognized option `--{whole}'"));
                }
                [&(_, option)] => option,
                _ => return complain(format!("option `--{shown}' is ambiguous")),
            };
            let mut value = equals.map(|at| tail(&arg, at + 3));
            if !takes_value(option) {
                if value.is_some() {
                    return complain(format!("option `--{shown}' doesn't allow an argument"));
                }
            } else if value.is_none() {
                value = args.next();
                if value.is_none() {
                    return complain(format!("option `--{shown}' requires an argument"));
                }
            }
            if let Some(command) = apply(&mut options, option, value) {
                return command;
            }
        } else if bytes.len() > 1 && bytes[0] == b'-' {
            for at in 1..bytes.len() {
                let option = bytes[at];
                if !b"ohnv?".contains(&option) {
                    let shown = String::from_utf8_lossy(&bytes[at..=at]);
                    return complain(format!("invalid option -- {shown}"));
                }
                let mut value = None;
                if takes_value(option) {
                    value = if at + 1 < bytes.len() {
                        Some(tail(&arg, at + 1))
                    } else {
                        args.next()
                    };
                    if value.is_none() {
                        let shown = char::from(option);
                        return complain(format!("option requires an argument -- {shown}"));
                    }
                }
                if let Some(command) = apply(&mut options, option, value) {
                    return command;
                }
                if takes_value(option) {
                    break;
                }
            }
        } else {
            options.inputs.push(arg);
        }
    }
    Command::Assemble(options)
}
