// SPDX-License-Identifier: MIT

use std::fmt;

/// How bad a [`Diagnostic`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Warning,
    /// An error. The assembler stops at all of them but the unknown `setemit` flag.
    Error,
}

/// A warning or error about one line of source.
///
/// File names and messages quote the source, so they are bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub file: Vec<u8>,
    pub line: i32,
    pub message: Vec<u8>,
}

impl Diagnostic {
    /// The line that the `picasso` program prints, with the newline.
    pub fn to_bytes(&self) -> Vec<u8> {
        let kind = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        let mut out = self.file.clone();
        out.extend_from_slice(format!(":{}: {kind}: ", self.line).as_bytes());
        out.extend_from_slice(&self.message);
        out.push(b'\n');
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(String::from_utf8_lossy(&self.to_bytes()).trim_end())
    }
}

impl std::error::Error for Diagnostic {}

/// The text of an error that does not have its place in the source yet.
pub(crate) struct Message(pub Vec<u8>);

pub(crate) type Result<T = ()> = std::result::Result<T, Message>;

/// Joins text and pieces of the source into a [`Message`].
macro_rules! message {
    ($($part:expr),+ $(,)?) => {{
        let mut text = Vec::new();
        $(text.extend_from_slice($part.as_ref());)+
        $crate::diagnostic::Message(text)
    }};
}

macro_rules! fail {
    ($($part:expr),+ $(,)?) => {
        return Err(message!($($part),+))
    };
}
