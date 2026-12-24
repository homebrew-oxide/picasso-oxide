// SPDX-License-Identifier: MIT
//! Splits a line into arguments.

use crate::diagnostic::Result;
use crate::num::is_space;

pub(crate) fn trim(mut text: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = text
        && is_space(*first)
    {
        text = rest;
    }
    while let [rest @ .., last] = text
        && is_space(*last)
    {
        text = rest;
    }
    text
}

/// What is left of a line.
pub(crate) struct Args<'a>(pub &'a [u8]);

impl<'a> Args<'a> {
    fn split(&mut self, delimiter: impl Fn(u8) -> bool) -> Option<&'a [u8]> {
        if self.0.is_empty() {
            return None;
        }
        let end = self.0.iter().position(|&c| delimiter(c));
        let token = &self.0[..end.unwrap_or(self.0.len())];
        self.0 = end.map_or(&[][..], |end| &self.0[end + 1..]);
        Some(token)
    }

    /// The text up to the next comma.
    pub fn comma(&mut self) -> Option<&'a [u8]> {
        self.split(|c| c == b',').map(trim)
    }

    /// The next word.
    pub fn word(&mut self) -> Option<&'a [u8]> {
        self.raw_word().map(trim)
    }

    /// The next word with other white space than blanks and tabs left on it,
    /// as picasso reads instruction names and `setemit` flags.
    pub fn raw_word(&mut self) -> Option<&'a [u8]> {
        let token = self.split(|c| c == b' ' || c == b'\t')?;
        while let [first, rest @ ..] = self.0
            && is_space(*first)
        {
            self.0 = rest;
        }
        Some(token)
    }

    pub fn next(&mut self) -> Result<&'a [u8]> {
        required(self.comma())
    }

    pub fn next_word(&mut self) -> Result<&'a [u8]> {
        required(self.word())
    }

    /// The name in `name(x, y, z, w)`.
    pub fn next_until_paren(&mut self) -> Result<&'a [u8]> {
        required(self.split(|c| c == b'(').map(trim))
    }

    /// The last of the values in parentheses, up to the closing one.
    pub fn last_value(&self) -> Result<&'a [u8]> {
        match self.0.iter().position(|&c| c == b')') {
            Some(end) => Ok(trim(&self.0[..end])),
            None => fail!("invalid syntax"),
        }
    }

    pub fn end(&mut self) -> Result {
        match self.comma() {
            Some(_) => fail!("too many parameters"),
            None => Ok(()),
        }
    }
}

fn required(token: Option<&[u8]>) -> Result<&[u8]> {
    match token {
        Some(token) => Ok(token),
        None => fail!("missing parameter"),
    }
}
