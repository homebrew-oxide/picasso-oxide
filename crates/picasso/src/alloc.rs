// SPDX-License-Identifier: MIT
//! Hands out uniform registers. Uniforms that the program sets grow from the
//! bottom of a range, constants of one file from its top.

use crate::program::UniformKind;

#[derive(Clone, Copy)]
pub(crate) struct Range {
    start: i32,
    end: i32,
    /// The lowest register that a constant of any file took.
    bound: i32,
    top: i32,
}

impl Range {
    fn new(start: i32, end: i32) -> Self {
        Self {
            start,
            end,
            bound: end,
            top: end,
        }
    }

    pub fn global(&mut self, size: i32) -> Option<i32> {
        let next = self.start.checked_add(size)?;
        (next <= self.bound).then(|| std::mem::replace(&mut self.start, next))
    }

    pub fn local(&mut self, size: i32) -> Option<i32> {
        let position = self.end.checked_sub(size)?;
        (position >= self.start).then(|| {
            self.bound = self.bound.min(position);
            self.end = position;
            position
        })
    }
}

pub(crate) struct Allocator {
    float: Range,
    int: Range,
    boolean: Range,
}

impl Allocator {
    pub fn new() -> Self {
        Self {
            float: Range::new(0x20, 0x80),
            int: Range::new(0x80, 0x84),
            boolean: Range::new(0x88, 0x98),
        }
    }

    /// The next file can use the constant registers again.
    pub fn next_file(&mut self) {
        for range in [&mut self.float, &mut self.int, &mut self.boolean] {
            range.end = range.top;
        }
    }

    pub fn start_geometry(&mut self, first_free: i32) {
        self.float = Range::new(first_free, 0x80);
        self.int = Range::new(0x80, 0x84);
        self.boolean = Range::new(0x88, 0x97);
    }

    pub fn of(&mut self, kind: UniformKind) -> &mut Range {
        match kind {
            UniformKind::Float => &mut self.float,
            UniformKind::Int => &mut self.int,
            UniformKind::Bool => &mut self.boolean,
        }
    }
}
