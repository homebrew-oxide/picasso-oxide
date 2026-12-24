// SPDX-License-Identifier: MIT
//! Registers, swizzles and conditions.

use crate::args::trim;
use crate::assembler::Assembler;
use crate::diagnostic::Result;
use crate::num::{atoi, strtoll};

/// Negation in bit 0, then a swizzle that keeps `xyzw` in place.
pub(crate) const DEFAULT_SOURCE: i32 = 0b00_01_10_11 << 1;

/// A parsed register. `reg` is in the space that the instructions use:
/// `v`/`o` from 0x00, `r` from 0x10, `c` from 0x20, `i` from 0x80, `b` from 0x88.
/// It can be out of range after an offset or through an alias.
#[derive(Clone, Copy)]
pub(crate) struct Register {
    pub reg: i32,
    /// Negation and swizzle.
    pub swizzle: i32,
    /// 1 to 3 for `a0.x`, `a0.y` and `aL`, 0 without an index register.
    pub index: u32,
}

impl Register {
    pub fn alias_value(self) -> i32 {
        self.reg | self.swizzle << 8
    }
}

/// The part of `name` that messages quote after it was parsed: what is in
/// front of the index, or else of the swizzle.
pub(crate) fn register_name(name: &[u8]) -> &[u8] {
    let end = name
        .iter()
        .position(|&c| c == b'[')
        .or_else(|| name.iter().position(|&c| c == b'.'));
    &name[..end.unwrap_or(name.len())]
}

pub(crate) fn index_register(name: &[u8]) -> Option<u32> {
    let is = |other: &str| name.eq_ignore_ascii_case(other.as_bytes());
    match () {
        _ if is("a0") || is("a0.x") => Some(1),
        _ if is("a1") || is("a0.y") => Some(2),
        _ if is("a2") || is("lcnt") || is("aL") => Some(3),
        _ => None,
    }
}

/// Returns the swizzle without the negation bit.
pub(crate) fn swizzle(text: &[u8]) -> Option<i32> {
    if text.len() > 4 {
        return None;
    }
    let mut out = 0;
    let mut component = 0;
    for i in 0..4 {
        if let Some(c) = text.get(i) {
            component = match c.to_ascii_lowercase() {
                b'x' | b'r' | b's' => 0,
                b'y' | b'g' | b't' => 1,
                b'z' | b'b' | b'p' => 2,
                b'w' | b'a' | b'q' => 3,
                _ => return None,
            };
        }
        out |= component << (6 - i * 2);
    }
    Some(out << 1)
}

pub(crate) fn is_register_name(name: &[u8]) -> bool {
    matches!(name, [c, d, ..] if b"ovrcib".contains(&c.to_ascii_lowercase()) && d.is_ascii_digit())
}

pub(crate) fn integer(text: &[u8], min: i64, max: i64) -> Result<i32> {
    let Some(value) = strtoll(text, 0) else {
        fail!("Invalid value: ", text);
    };
    if value < min || value > max {
        let range = format!("({}..{}): {}", min as i32, max as u32, value as i32);
        fail!("Value out of range ", range);
    }
    Ok(value as i32)
}

pub(crate) fn condition_operator(name: &[u8]) -> Result<u32> {
    const NAMES: [&str; 6] = ["eq", "ne", "lt", "le", "gt", "ge"];
    let found = NAMES
        .iter()
        .position(|n| name.eq_ignore_ascii_case(n.as_bytes()));
    match found {
        Some(operator) => Ok(operator as u32),
        None => fail!("invalid conditional operator: ", name),
    }
}

/// One side of a condition: `cmp.x` or `cmp.y`, negated with `!`.
fn condition_term(mut text: &[u8], flags: &mut u32) -> Result<u32> {
    let mut negation = 0;
    while let [b'!', rest @ ..] = text {
        negation ^= 1;
        text = rest;
    }
    let (which, bit) = if text.eq_ignore_ascii_case(b"cmp.x") {
        (0, 25)
    } else if text.eq_ignore_ascii_case(b"cmp.y") {
        (1, 24)
    } else {
        fail!("invalid condition register: ", text);
    };
    *flags ^= negation << bit;
    Ok(which)
}

/// The condition bits of `ifc`, `callc`, `jmpc` and `breakc`.
pub(crate) fn condition(text: &[u8]) -> Result<u32> {
    let mut flags = 1 << 24 | 1 << 25;
    let mut first = text;
    let mut second = None;
    if let Some(at) = text.iter().position(|&c| c == b'&' || c == b'|') {
        let operator = text[at];
        let mut rest = &text[at + 1..];
        if rest.first() == Some(&operator) {
            rest = &rest[1..];
        }
        first = trim(&text[..at]);
        if operator == b'&' {
            flags |= 1 << 22;
        }
        second = Some(condition_term(trim(rest), &mut flags)?);
    }
    let first = condition_term(first, &mut flags)?;
    match second {
        Some(second) if second == first => fail!("condition register checked twice"),
        Some(_) => {}
        None => flags |= (first + 2) << 22,
    }
    Ok(flags)
}

impl Assembler {
    /// A register or the name of an alias, with its negation, offset, index and swizzle.
    pub(crate) fn register(&mut self, text: &[u8], allow_index: bool) -> Result<Register> {
        let mut out = Register {
            reg: 0,
            swizzle: DEFAULT_SOURCE,
            index: 0,
        };
        let mut name = text;
        if let [b'-', rest @ ..] = name {
            out.swizzle |= 1;
            name = rest;
        }
        let mut offset = 0;
        let mut after = name;
        let mut indexed = false;
        if let Some(open) = name.iter().position(|&c| c == b'[') {
            let Some(length) = name[open..].iter().position(|&c| c == b']') else {
                fail!("missing closing bracket: ", name);
            };
            let mut inside = trim(&name[open + 1..open + length]);
            after = &name[open + length + 1..];
            name = &name[..open];
            indexed = true;
            if let Some(index) = index_register(inside) {
                if !allow_index {
                    fail!("index register not allowed here: ", inside);
                }
                out.index = index;
            } else if let Some(plus) = inside.iter().position(|&c| c == b'+') {
                if !allow_index {
                    fail!("index register not allowed here: ", inside);
                }
                let register = trim(&inside[..plus]);
                inside = trim(&inside[plus + 1..]);
                let Some(index) = index_register(register) else {
                    fail!("invalid index register: ", register);
                };
                out.index = index;
            }
            offset = atoi(inside);
            if offset < 0 {
                fail!("invalid register offset: ", inside);
            }
        }
        if let Some(dot) = after.iter().position(|&c| c == b'.') {
            let mask = &after[dot + 1..];
            // Without an index, the swizzle is part of the name and comes off it.
            if !indexed {
                name = &name[..dot];
            }
            let Some(swizzle) = swizzle(mask) else {
                fail!("invalid swizzling mask: ", mask);
            };
            out.swizzle = swizzle | out.swizzle & 1;
        }

        if let Some(&value) = self.aliases.get(name) {
            out.reg = (value & 0xFF).wrapping_add(offset);
            out.swizzle ^= value >> 8 & 1;
            let inner = value >> 9;
            let mut combined = out.swizzle & 1;
            for j in 0..4 {
                let component = out.swizzle >> (7 - j * 2) & 3;
                let component = inner >> (6 - component * 2) & 3;
                combined |= component << (6 - j * 2) << 1;
            }
            out.swizzle = combined;
            return Ok(out);
        }

        if !is_register_name(name) {
            fail!("invalid register: ", name);
        }
        let number = integer(&name[1..], 0, 255)?;
        // Upper case names pass without a range check, as in picasso.
        let (base, count, kind) = match name[0] {
            b'o' => (0, self.dvle().max_outputs(), "output"),
            b'v' => (0, 0x0F, "input"),
            b'r' => (0x10, 0x10, "temporary"),
            b'c' => (0x20, 0x60, "floating-point vector uniform"),
            b'i' => (0x80, 0x08, "integer vector uniform"),
            b'b' => (0x88, 0x10, "boolean uniform"),
            _ => (0, i32::MAX, ""),
        };
        if number >= count {
            fail!("invalid ", kind, " register: ", name);
        }
        out.reg = base + number;
        if out.index != 0 && !(0x20..0x80).contains(&out.reg) {
            fail!("index register not allowed with this kind of register");
        }
        out.reg = out.reg.wrapping_add(offset);
        Ok(out)
    }
}
