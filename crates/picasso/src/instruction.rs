// SPDX-License-Identifier: MIT
//! The instructions.

use crate::args::Args;
use crate::assembler::{Assembler, Block};
use crate::diagnostic::{Result, Severity};
use crate::opcode as op;
use crate::opdesc::{self, pack};
use crate::operand::{Register, condition, condition_operator, integer, register_name};

#[derive(Clone, Copy)]
enum Form {
    /// No operands.
    Bare,
    /// Two sources. The number is the form with the sources swapped in width.
    Binary(Option<u32>),
    Unary,
    Mova,
    Compare,
    /// `mad` and `madi`.
    Fused,
    SetEmit,
    Call,
    Loop,
    /// Depends on the condition flags.
    Conditional,
    /// Depends on a boolean uniform.
    Uniform,
}

#[rustfmt::skip]
const INSTRUCTIONS: &[(&str, u32, Form)] = &[
    ("nop", op::NOP, Form::Bare),
    ("end", op::END, Form::Bare),
    ("emit", op::EMIT, Form::Bare),
    ("break", op::BREAK, Form::Bare),
    ("add", op::ADD, Form::Binary(None)),
    ("dp3", op::DP3, Form::Binary(None)),
    ("dp4", op::DP4, Form::Binary(None)),
    ("dph", op::DPH, Form::Binary(Some(op::DPHI))),
    ("dphi", op::DPH, Form::Binary(Some(op::DPHI))),
    ("dst", op::DST, Form::Binary(Some(op::DSTI))),
    ("dsti", op::DST, Form::Binary(Some(op::DSTI))),
    ("mul", op::MUL, Form::Binary(None)),
    ("sge", op::SGE, Form::Binary(Some(op::SGEI))),
    ("sgei", op::SGE, Form::Binary(Some(op::SGEI))),
    ("slt", op::SLT, Form::Binary(Some(op::SLTI))),
    ("slti", op::SLT, Form::Binary(Some(op::SLTI))),
    ("max", op::MAX, Form::Binary(None)),
    ("min", op::MIN, Form::Binary(None)),
    ("ex2", op::EX2, Form::Unary),
    ("lg2", op::LG2, Form::Unary),
    ("litp", op::LITP, Form::Unary),
    ("flr", op::FLR, Form::Unary),
    ("rcp", op::RCP, Form::Unary),
    ("rsq", op::RSQ, Form::Unary),
    ("mov", op::MOV, Form::Unary),
    ("mova", op::MOVA, Form::Mova),
    ("cmp", op::CMP, Form::Compare),
    ("call", op::CALL, Form::Call),
    ("for", op::FOR, Form::Loop),
    ("breakc", op::BREAKC, Form::Conditional),
    ("callc", op::CALLC, Form::Conditional),
    ("ifc", op::IFC, Form::Conditional),
    ("jmpc", op::JMPC, Form::Conditional),
    ("callu", op::CALLU, Form::Uniform),
    ("ifu", op::IFU, Form::Uniform),
    ("jmpu", op::JMPU, Form::Uniform),
    ("mad", op::MAD, Form::Fused),
    ("madi", op::MAD, Form::Fused),
    ("setemit", op::SETEMIT, Form::SetEmit),
];

/// The sources of a `mad` and the narrow sources of others reach `v` and `r` only.
fn narrow(source: Register, name: &[u8], number: u32) -> Result {
    in_range(source, name, number, 0x20)
}

fn wide(source: Register, name: &[u8], number: u32) -> Result {
    in_range(source, name, number, 0x80)
}

fn in_range(source: Register, name: &[u8], number: u32, end: i32) -> Result {
    if !(0..end).contains(&source.reg) {
        let number = number.to_string();
        fail!("invalid source", number, " register: ", register_name(name));
    }
    Ok(())
}

fn no_index(source: Register, number: u32) -> Result {
    if source.index != 0 {
        let number = number.to_string();
        fail!("index register not allowed in source", number);
    }
    Ok(())
}

/// The GPU reads one input register per instruction.
fn two_inputs(a: i32, b: i32) -> bool {
    a < 0x10 && b < 0x10 && a != b
}

fn target(name: &[u8]) -> Result<&[u8]> {
    if !crate::assembler::is_identifier(name) {
        fail!("invalid target: ", name);
    }
    Ok(name)
}

impl Assembler {
    pub(crate) fn instruction(&mut self, name: &[u8], args: &mut Args) -> Result {
        let found = INSTRUCTIONS
            .iter()
            .find(|i| name.eq_ignore_ascii_case(i.0.as_bytes()));
        let Some(&(_, opcode, form)) = found else {
            fail!("invalid instruction: ", name);
        };
        let word = opcode << 26;
        match form {
            Form::Bare => {
                args.end()?;
                self.code.push(word);
            }
            Form::Binary(swapped) => self.binary(opcode, swapped, args)?,
            Form::Unary => {
                let destination = args.next()?;
                let source = args.next()?;
                args.end()?;
                let destination = self.destination(destination)?;
                let name = source;
                let source = self.register(name, true)?;
                wide(source, name, 1)?;
                let value = pack(write_mask(self, destination), source.swizzle as u32, 0, 0);
                let index = self.opdescs.add(opcode, value, opdesc::MASK_D1)?;
                self.code.push(
                    word | index
                        | (source.reg as u32) << 12
                        | source.index << 19
                        | (destination.reg as u32) << 21,
                );
            }
            Form::Mova => {
                let destination = args.next()?;
                let source = args.next()?;
                args.end()?;
                let is = |names: [&str; 2]| {
                    names
                        .iter()
                        .any(|n| destination.eq_ignore_ascii_case(n.as_bytes()))
                };
                let mask = match () {
                    _ if is(["a0", "a0.x"]) => 0b1000,
                    _ if is(["a1", "a0.y"]) => 0b0100,
                    _ if is(["a01", "a0.xy"]) => 0b1100,
                    _ => fail!("invalid destination register for mova: ", destination),
                };
                let name = source;
                let source = self.register(name, true)?;
                wide(source, name, 1)?;
                let value = pack(mask, source.swizzle as u32, 0, 0);
                let index = self.opdescs.add(opcode, value, opdesc::MASK_D1)?;
                self.code
                    .push(word | index | (source.reg as u32) << 12 | source.index << 19);
            }
            Form::Compare => {
                let first = args.next()?;
                let x = args.next()?;
                let y = args.next()?;
                let second = args.next()?;
                args.end()?;
                let name = first;
                let first = self.register(name, true)?;
                wide(first, name, 1)?;
                let x = condition_operator(x)?;
                let y = condition_operator(y)?;
                let name = second;
                let second = self.register(name, false)?;
                narrow(second, name, 2)?;
                let value = pack(0, first.swizzle as u32, second.swizzle as u32, 0);
                let index = self.opdescs.add(opcode, value, opdesc::MASK_12)?;
                self.code.push(
                    word | index
                        | (second.reg as u32) << 7
                        | (first.reg as u32) << 12
                        | first.index << 19
                        | y << 21
                        | x << 24,
                );
            }
            Form::Fused => self.fused(args)?,
            Form::SetEmit => {
                let vertex = args.next()?;
                let flags = args.comma();
                args.end()?;
                let vertex = integer(vertex, 0, 2)? as u32;
                let (mut primitive, mut invert) = (0, 0);
                let mut flags = Args(flags.unwrap_or_default());
                while let Some(flag) = flags.raw_word() {
                    let is = |n: &str| flag.eq_ignore_ascii_case(n.as_bytes());
                    if is("prim") || is("primitive") {
                        primitive = 1;
                    } else if is("inv") || is("invert") {
                        invert = 1;
                    } else {
                        let text = message!("unknown setemit flag: ", flag);
                        self.report(Severity::Error, text);
                    }
                }
                let dvle = self.dvle();
                if !dvle.geometry {
                    dvle.geometry = true;
                    dvle.compatible_geometry = true;
                }
                self.code
                    .push(word | invert << 22 | primitive << 23 | vertex << 24);
            }
            Form::Call => {
                let name = args.next()?;
                args.end()?;
                self.call_later(target(name)?);
                self.code.push(word);
            }
            Form::Loop => {
                let register = args.next()?;
                args.end()?;
                let name = register;
                let register = self.register(name, false)?.reg;
                if !(0x80..0x88).contains(&register) {
                    fail!("invalid integer vector uniform: ", register_name(name));
                }
                self.open(Block::Loop {
                    at: self.code.len(),
                })?;
                self.code.push(word | (register as u32 - 0x80) << 22);
            }
            Form::Conditional => {
                let flags = condition(args.next()?)?;
                if opcode == op::CALLC || opcode == op::JMPC {
                    let name = args.next()?;
                    args.end()?;
                    let name = target(name)?;
                    if opcode == op::CALLC {
                        self.call_later(name);
                    } else {
                        self.jump_later(name);
                    }
                } else {
                    args.end()?;
                    if opcode == op::IFC {
                        self.open(Block::If {
                            at: self.code.len(),
                            else_at: None,
                        })?;
                    }
                }
                self.code.push(word | flags);
            }
            Form::Uniform => {
                let mut name = args.next()?;
                let mut negation = 0;
                if let [b'!', rest @ ..] = name {
                    if opcode != op::JMPU {
                        let which = if opcode == op::CALLU { "CALLU" } else { "IFU" };
                        fail!("Inverting the condition is not supported by ", which);
                    }
                    negation = 1;
                    name = rest;
                }
                let register = self.boolean(name)?;
                if opcode == op::IFU {
                    args.end()?;
                    self.open(Block::If {
                        at: self.code.len(),
                        else_at: None,
                    })?;
                } else {
                    let name = args.next()?;
                    args.end()?;
                    let name = target(name)?;
                    if opcode == op::CALLU {
                        self.call_later(name);
                    } else {
                        self.jump_later(name);
                    }
                }
                self.code.push(word | (register - 0x88) << 22 | negation);
            }
        }
        Ok(())
    }

    pub(crate) fn boolean(&mut self, name: &[u8]) -> Result<u32> {
        let register = self.register(name, false)?.reg;
        if !(0x88..0x98).contains(&register) {
            fail!("invalid boolean uniform: ", register_name(name));
        }
        Ok(register as u32)
    }

    fn destination(&mut self, name: &[u8]) -> Result<Register> {
        let register = self.register(name, false)?;
        if !(0..0x20).contains(&register.reg) {
            fail!("invalid destination register: ", register_name(name));
        }
        Ok(register)
    }

    fn binary(&mut self, opcode: u32, swapped: Option<u32>, args: &mut Args) -> Result {
        let destination = args.next()?;
        let first_name = args.next()?;
        let second_name = args.next()?;
        args.end()?;
        let destination = self.destination(destination)?;
        let first = self.register(first_name, true)?;
        let second = self.register(second_name, true)?;
        let swapped = swapped.filter(|_| first.reg < 0x20 && second.reg >= 0x20);
        if swapped.is_none() {
            wide(first, first_name, 1)?;
            narrow(second, second_name, 2)?;
            no_index(second, 2)?;
        } else {
            narrow(first, first_name, 1)?;
            no_index(first, 1)?;
            wide(second, second_name, 2)?;
        }
        if two_inputs(first.reg, second.reg) {
            fail!("source operands must be different input registers (v0..v15)");
        }
        let value = pack(
            write_mask(self, destination),
            first.swizzle as u32,
            second.swizzle as u32,
            0,
        );
        let index = self.opdescs.add(opcode, value, opdesc::MASK_D12)?;
        let (second_reg, first_reg) = (second.reg as u32, first.reg as u32);
        let common = index | second_reg << 7 | (destination.reg as u32) << 21;
        self.code.push(match swapped {
            None => opcode << 26 | common | first_reg << 12 | first.index << 19,
            Some(swapped) => swapped << 26 | common | first_reg << 14 | second.index << 19,
        });
        Ok(())
    }

    fn fused(&mut self, args: &mut Args) -> Result {
        let destination = args.next()?;
        let first_name = args.next()?;
        let second_name = args.next()?;
        let third_name = args.next()?;
        args.end()?;
        let destination = self.destination(destination)?;
        let first = self.register(first_name, false)?;
        // picasso calls this one source2 too.
        narrow(first, first_name, 2)?;
        let second = self.register(second_name, true)?;
        let third = self.register(third_name, true)?;
        let inverted =
            second.reg < 0x20 && (third.reg >= 0x20 || third.index != 0 && second.index == 0);
        if inverted {
            narrow(second, second_name, 2)?;
            wide(third, third_name, 3)?;
            no_index(second, 2)?;
        } else {
            wide(second, second_name, 2)?;
            narrow(third, third_name, 3)?;
            no_index(third, 2)?;
        }
        let (a, b, c) = (first.reg, second.reg, third.reg);
        if two_inputs(a, b) || two_inputs(b, c) || two_inputs(c, a) {
            fail!("source registers must be different input registers (v0..v15)");
        }
        let value = pack(
            write_mask(self, destination),
            first.swizzle as u32,
            second.swizzle as u32,
            third.swizzle as u32,
        );
        let index = self
            .opdescs
            .add_mad(value, opdesc::MASK_D123, &mut self.code)?;
        let common = index | (c as u32) << 5 | (a as u32) << 17 | (destination.reg as u32) << 24;
        self.code.push(if inverted {
            op::MADI << 26 | common | (b as u32) << 12 | third.index << 22
        } else {
            op::MAD << 26 | common | (b as u32) << 10 | second.index << 22
        });
        Ok(())
    }
}

fn write_mask(assembler: &mut Assembler, destination: Register) -> u32 {
    assembler.component_mask(destination.swizzle, true)
}
