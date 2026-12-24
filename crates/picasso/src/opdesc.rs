// SPDX-License-Identifier: MIT
//! The table of operand descriptors that the instructions share.

use crate::diagnostic::Result;
use crate::opcode;

const LIMIT: usize = 128;
/// `mad` only has five bits for its descriptor.
const MAD_LIMIT: usize = 32;

pub(crate) const MASK_D123: u32 = pack(0xF, 0x1FF, 0x1FF, 0x1FF);
pub(crate) const MASK_D12: u32 = pack(0xF, 0x1FF, 0x1FF, 0);
pub(crate) const MASK_D1: u32 = pack(0xF, 0x1FF, 0, 0);
pub(crate) const MASK_12: u32 = pack(0, 0x1FF, 0x1FF, 0);

/// Destination mask and three sources with their negation bits.
pub(crate) const fn pack(destination: u32, first: u32, second: u32, third: u32) -> u32 {
    destination | first << 4 | second << 13 | third << 22
}

#[derive(Clone, Copy)]
struct Entry {
    value: u32,
    /// The bits that an instruction reads.
    used: u32,
}

#[derive(Default)]
pub(crate) struct Table {
    entries: Vec<Entry>,
    /// The slots below 32 that a `mad` holds.
    mad: u32,
}

/// Drops the source components that the instruction does not read.
fn read_bits(op: u32, value: u32, mask: u32) -> u32 {
    let lane = |i: u32| 3 << (6 - i * 2);
    let written = |i: u32| value & 1 << (3 - i) != 0;
    let (mut first, mut second, mut third) = (0, 0, 0);
    match op {
        opcode::ADD
        | opcode::MUL
        | opcode::SGE
        | opcode::SLT
        | opcode::FLR
        | opcode::MAX
        | opcode::MIN
        | opcode::MOV
        | opcode::MAD => {
            first = (0..4)
                .filter(|&i| !written(i))
                .map(lane)
                .fold(0, |a, b| a | b);
            second = first;
            third = first;
        }
        opcode::DP3 => (first, second) = (lane(3), lane(3)),
        opcode::DPH => first = lane(3),
        opcode::EX2 | opcode::LG2 | opcode::RCP | opcode::RSQ => {
            first = lane(1) | lane(2) | lane(3)
        }
        opcode::MOVA | opcode::CMP => {
            first = lane(2) | lane(3);
            if op == opcode::MOVA {
                first |= (0..2)
                    .filter(|&i| !written(i))
                    .map(lane)
                    .fold(0, |a, b| a | b);
            }
        }
        _ => {}
    }
    mask & !pack(0, first << 1, second << 1, third << 1)
}

impl Table {
    /// The descriptors in the order of their numbers.
    pub fn values(&self) -> Vec<u32> {
        self.entries.iter().map(|e| e.value).collect()
    }

    /// The number of a descriptor that agrees with `value` in all bits that
    /// both sides read.
    fn find_or_add(&mut self, op: u32, value: u32, mask: u32) -> Result<usize> {
        let used = read_bits(op, value, mask);
        let found = self.entries.iter().position(|entry| {
            let both = used & entry.used;
            value & both == entry.value & both
        });
        if let Some(found) = found {
            let entry = &mut self.entries[found];
            entry.value = entry.value & !used | value & used;
            entry.used |= used;
            return Ok(found);
        }
        if self.entries.len() == LIMIT {
            fail!("too many operand descriptors (limit is 128)");
        }
        self.entries.push(Entry { value, used });
        Ok(self.entries.len() - 1)
    }

    pub fn add(&mut self, op: u32, value: u32, mask: u32) -> Result<u32> {
        self.find_or_add(op, value, mask).map(|i| i as u32)
    }

    /// Like [`Table::add`] for `mad`. A descriptor past its reach changes
    /// places with a low one, which rewrites the instructions in `code`.
    pub fn add_mad(&mut self, value: u32, mask: u32, code: &mut [u32]) -> Result<u32> {
        let mut index = self.find_or_add(opcode::MAD, value, mask)?;
        if index >= MAD_LIMIT {
            let free = self.mad.trailing_ones() as usize;
            if free == MAD_LIMIT {
                fail!("opdesc allocation error");
            }
            self.swap(free, index, code);
            index = free;
        }
        self.mad |= 1 << index;
        Ok(index as u32)
    }

    fn swap(&mut self, a: usize, b: usize, code: &mut [u32]) {
        self.entries.swap(a, b);
        let (a, b) = (a as u32, b as u32);
        for word in code {
            let op = *word >> 26;
            if op < 0x20 || op & !1 == opcode::CMP {
                let index = *word & 0x7F;
                if index == a {
                    *word = *word & !0x7F | b;
                } else if index == b {
                    *word = *word & !0x7F | a;
                }
            }
        }
    }
}
