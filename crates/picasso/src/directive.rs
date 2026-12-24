// SPDX-License-Identifier: MIT
//! The directives.

use crate::args::{Args, trim};
use crate::assembler::{Assembler, Block, is_identifier};
use crate::diagnostic::Result;
use crate::num::{atof, atoi};
use crate::opcode as op;
use crate::operand::{DEFAULT_SOURCE, is_register_name, register_name, swizzle};
use crate::program::{Constant, Geometry, Output, OutputType, Uniform, UniformKind, Value};

/// How many uniforms, and how many constants, one program can hold.
const TABLE_SIZE: usize = 0x60;

fn identifier(name: &[u8]) -> Result<&[u8]> {
    if !is_identifier(name) {
        fail!("invalid identifier: ", name);
    }
    Ok(name)
}

/// A declaration such as `name[size]`.
enum Brackets<'a> {
    None,
    Unclosed,
    Closed {
        before: &'a [u8],
        inside: &'a [u8],
        after: &'a [u8],
    },
}

fn brackets(text: &[u8]) -> Brackets<'_> {
    let Some(open) = text.iter().position(|&c| c == b'[') else {
        return Brackets::None;
    };
    match text[open..].iter().position(|&c| c == b']') {
        Some(length) => Brackets::Closed {
            before: &text[..open],
            inside: trim(&text[open + 1..open + length]),
            after: &text[open + length + 1..],
        },
        None => Brackets::Unclosed,
    }
}

/// The four values of `(x, y, z, w)` without the opening parenthesis.
fn values<'a>(args: &mut Args<'a>) -> Result<[&'a [u8]; 4]> {
    let x = args.next()?;
    let y = args.next()?;
    let z = args.next()?;
    Ok([x, y, z, args.last_value()?])
}

fn value(kind: UniformKind, text: [&[u8]; 4]) -> Value {
    match kind {
        UniformKind::Float => Value::Float(text.map(|t| atof(t) as f32)),
        _ => Value::Int(text.map(|t| atoi(t) as u8)),
    }
}

fn boolean(text: &[u8]) -> Result<bool> {
    let is = |names: [&str; 3]| {
        names
            .iter()
            .any(|n| text.eq_ignore_ascii_case(n.as_bytes()))
    };
    match () {
        _ if is(["true", "on", "1"]) => Ok(true),
        _ if is(["false", "off", "0"]) => Ok(false),
        _ => fail!("invalid bool value: ", text),
    }
}

impl Assembler {
    pub(crate) fn directive(&mut self, name: &[u8], args: &mut Args) -> Result {
        match name.to_ascii_lowercase().as_slice() {
            b"proc" => self.proc(args),
            b"else" => self.else_branch(args),
            b"end" => self.end(args),
            b"alias" => self.alias(args),
            b"fvec" => self.uniform(UniformKind::Float, args),
            b"ivec" => self.uniform(UniformKind::Int, args),
            b"bool" => self.uniform(UniformKind::Bool, args),
            b"constf" => self.constant(UniformKind::Float, args),
            b"consti" => self.constant(UniformKind::Int, args),
            b"constfa" => self.constant_array(args),
            b"in" => self.input(args),
            b"out" => self.output(args),
            b"entry" => self.entry(args),
            b"nodvle" => self.no_dvle(args),
            b"gsh" => self.geometry(args),
            b"setf" => self.set(UniformKind::Float, args),
            b"seti" => self.set(UniformKind::Int, args),
            b"setb" => self.set_bool(args),
            _ => fail!("invalid instruction: ", name),
        }
    }

    fn proc(&mut self, args: &mut Args) -> Result {
        let name = args.next()?;
        args.end()?;
        self.open(Block::Proc {
            at: self.code.len(),
            name: name.to_vec(),
        })?;
        if self.procs.contains_key(name) {
            fail!("proc already exists: ", name);
        }
        Ok(())
    }

    /// The GPU does not allow some instructions to close a block.
    fn ends_in_flow_control(&self, loop_block: bool) -> bool {
        let Some(last) = self.code.last() else {
            return false;
        };
        match last >> 26 {
            op::JMPC | op::JMPU | op::CALL | op::CALLC | op::CALLU => true,
            op::BREAK | op::BREAKC => loop_block,
            _ => false,
        }
    }

    fn else_branch(&mut self, args: &mut Args) -> Result {
        args.end()?;
        let (at, else_at) = match self.blocks.last() {
            Some(&Block::If { at, else_at }) => (at, else_at),
            _ => fail!(".else with unmatched IF"),
        };
        if else_at.is_some() {
            fail!("spurious .else");
        }
        if self.after_block {
            self.padding_nop();
            self.after_block = false;
        } else if self.ends_in_flow_control(false) || self.code.len() - at < 2 {
            self.padding_nop();
        }
        let here = self.code.len();
        if let Some(Block::If { else_at, .. }) = self.blocks.last_mut() {
            *else_at = Some(here);
        }
        self.patch_destination(at, here as u32);
        Ok(())
    }

    fn end(&mut self, args: &mut Args) -> Result {
        args.end()?;
        let Some(block) = self.blocks.pop() else {
            fail!(".end with unmatched block");
        };
        let (at, minimum, loop_block) = match &block {
            Block::Array => return self.end_array(),
            Block::Proc { at, .. } => (*at, 1, false),
            Block::Loop { at } => (*at, 2, true),
            Block::If { at, .. } => (*at, 2, false),
        };
        if self.after_block {
            self.padding_nop();
            self.after_block = false;
        } else if !self.code.is_empty()
            && (self.ends_in_flow_control(loop_block) || self.code.len() - at < minimum)
        {
            self.padding_nop();
        }
        let here = self.code.len();
        match block {
            Block::Proc { at, name } => {
                let range = (at as u32, (here - at) as u32);
                self.procs.entry(name).or_insert(range);
            }
            Block::Loop { at } => {
                self.patch_destination(at, (here as u32).wrapping_sub(1));
                self.after_block = true;
            }
            Block::If { at, else_at } => {
                match else_at {
                    None => self.patch_destination(at, here as u32),
                    Some(else_at) => {
                        self.code[at] = self.code[at] & !0x3FF | (here - else_at) as u32;
                    }
                }
                self.after_block = true;
            }
            Block::Array => {}
        }
        Ok(())
    }

    fn alias(&mut self, args: &mut Args) -> Result {
        let name = args.next_word()?;
        let register = args.next_word()?;
        args.end()?;
        if !is_identifier(name) {
            fail!("invalid alias name: ", name);
        }
        if is_register_name(name) {
            fail!("cannot redefine register");
        }
        let register = self.register(register, false)?;
        self.unused_name(name)?;
        self.aliases.insert(name.to_vec(), register.alias_value());
        Ok(())
    }

    fn unused_name(&self, name: &[u8]) -> Result {
        if self.aliases.contains_key(name) {
            fail!("identifier already used: ", name);
        }
        Ok(())
    }

    fn define(&mut self, name: &[u8], register: i32) {
        self.aliases
            .insert(name.to_vec(), register | DEFAULT_SOURCE << 8);
    }

    fn uniform(&mut self, kind: UniformKind, args: &mut Args) -> Result {
        let dvle = self.dvle();
        let own_space = dvle.uses_geometry_space();
        while let Some(text) = args.comma() {
            let mut name = text;
            let mut size = 1;
            match brackets(text) {
                Brackets::None => {}
                Brackets::Unclosed => fail!("missing closing bracket: ", text),
                Brackets::Closed { before, inside, .. } => {
                    name = before;
                    size = atoi(inside);
                    if size < 1 {
                        fail!("invalid uniform size: ", name, "[", inside, "]");
                    }
                }
            }
            if !is_identifier(name) {
                fail!("invalid uniform name: ", name);
            }
            self.unused_name(name)?;

            // Geometry shaders with their own space do not share uniforms.
            let shared = (!own_space)
                .then(|| self.uniforms.iter().find(|u| u.name == name))
                .flatten();
            let position = match shared {
                Some(uniform) if uniform.kind != kind => {
                    fail!("mismatched uniform type: ", name);
                }
                Some(uniform) if uniform.size != size => {
                    let size = uniform.size.to_string();
                    fail!(
                        "uniform '",
                        name,
                        "' previously declared as having size ",
                        size
                    );
                }
                Some(uniform) => uniform.position,
                None => {
                    if self.uniforms.len() == TABLE_SIZE {
                        fail!("too many global uniforms: ", name);
                    }
                    let space = usize::from(own_space);
                    match self.allocators[space].of(kind).global(size) {
                        Some(position) => position,
                        None => {
                            let size = size.to_string();
                            fail!("not enough uniform space: ", name, "[", size, "]");
                        }
                    }
                }
            };
            let uniform = Uniform {
                name: name.to_vec(),
                position,
                size,
                kind,
            };
            if !own_space {
                self.uniforms.push(uniform.clone());
            }
            if !name.starts_with(b"_") {
                let dvle = self.dvle();
                if dvle.uniforms.len() == TABLE_SIZE {
                    fail!("too many referenced uniforms: ", name);
                }
                dvle.uniforms.push(uniform);
            }
            self.define(name, position);
        }
        Ok(())
    }

    fn add_constant(&mut self, register: i32, value: Value) -> Result {
        let dvle = self.dvle();
        if dvle.constants.len() == TABLE_SIZE {
            fail!("too many local constants");
        }
        dvle.constants.push(Constant { register, value });
        Ok(())
    }

    fn constant(&mut self, kind: UniformKind, args: &mut Args) -> Result {
        let space = usize::from(self.dvle().uses_geometry_space());
        let name = args.next_until_paren()?;
        let text = values(args)?;
        self.unused_name(name)?;
        let Some(register) = self.allocators[space].of(kind).local(1) else {
            fail!("not enough space for local constant '", name, "'");
        };
        self.add_constant(register, value(kind, text))?;
        self.define(name, register);
        Ok(())
    }

    fn constant_array(&mut self, args: &mut Args) -> Result {
        if matches!(self.blocks.last(), Some(Block::Array)) {
            if self.array.size == Some(self.array.values.len()) {
                let size = self.array.values.len().to_string();
                fail!("too many elements in the array, expected ", size);
            }
            let Some(x) = args.next()?.strip_prefix(b"(") else {
                fail!("invalid syntax");
            };
            let y = args.next()?;
            let z = args.next()?;
            let w = args.last_value()?;
            self.array.values.push([x, y, z, w].map(|t| atof(t) as f32));
            return Ok(());
        }

        let text = args.next()?;
        args.end()?;
        self.room_for_block()?;
        let (name, size) = match brackets(text) {
            Brackets::None => fail!("missing opening bracket: ", text),
            Brackets::Unclosed => fail!("missing closing bracket: ", text),
            Brackets::Closed {
                before,
                inside,
                after,
            } => {
                let rest = trim(after);
                if !rest.is_empty() {
                    fail!("garbage found: ", rest);
                }
                (before, inside)
            }
        };
        if !size.is_empty() {
            let count = atoi(size);
            if count <= 0 {
                fail!("invalid array size: ", name, "[", size, "]");
            }
            self.array.size = Some(count as usize);
        }
        if !is_identifier(name) {
            fail!("invalid array name: ", name);
        }
        self.array.name = name.to_vec();
        self.blocks.push(Block::Array);
        Ok(())
    }

    fn end_array(&mut self) -> Result {
        let space = usize::from(self.dvle().uses_geometry_space());
        let array = std::mem::take(&mut self.array);
        let name = array.name;
        self.unused_name(&name)?;
        let size = array.values.len().max(array.size.unwrap_or(0));
        if size == 0 {
            fail!("no elements have been specified in array '", name, "'");
        }
        let allocator = self.allocators[space].of(UniformKind::Float);
        let Some(position) = i32::try_from(size).ok().and_then(|n| allocator.local(n)) else {
            fail!("not enough space for local constant array '", name, "'");
        };
        let dvle = self.dvle();
        if dvle.constants.len() + size > TABLE_SIZE {
            fail!("too many local constants");
        }
        let values = array.values.into_iter().chain(std::iter::repeat([0.0; 4]));
        dvle.constants.extend(
            (position..)
                .zip(values)
                .take(size)
                .map(|(register, v)| Constant {
                    register,
                    value: Value::Float(v),
                }),
        );
        self.define(&name, position);
        Ok(())
    }

    fn set(&mut self, kind: UniformKind, args: &mut Args) -> Result {
        self.dvle();
        let name = args.next_until_paren()?;
        let text = values(args)?;
        let register = self.register(name, false)?.reg;
        let (range, what) = match kind {
            UniformKind::Float => (0x20..0x80, "floating point"),
            _ => (0x80..0x84, "integer"),
        };
        if !range.contains(&register) {
            let name = register_name(name);
            fail!("invalid ", what, " vector uniform: ", name);
        }
        self.add_constant(register, value(kind, text))
    }

    fn set_bool(&mut self, args: &mut Args) -> Result {
        self.dvle();
        let name = args.next_word()?;
        let text = args.next_word()?;
        args.end()?;
        let register = self.boolean(name)?;
        let value = boolean(text)?;
        self.add_constant(register as i32, Value::Bool(value))
    }

    fn input(&mut self, args: &mut Args) -> Result {
        self.dvle();
        let name = args.next_word()?;
        let register = args.word();
        args.end()?;
        let name = identifier(name)?;
        self.unused_name(name)?;
        let position = match register {
            Some(text) => {
                let register = self.register(text, false)?.reg;
                if !(0..0x10).contains(&register) {
                    fail!("invalid input register: ", register_name(text));
                }
                register
            }
            None => match self.dvle().free_input() {
                Some(register) => register,
                None => fail!("too many inputs"),
            },
        };
        let dvle = self.dvle();
        if dvle.uniforms.len() == TABLE_SIZE {
            fail!("too many uniforms in DVLE");
        }
        dvle.input_mask |= 1 << position;
        dvle.uniforms.push(Uniform {
            name: name.to_vec(),
            position,
            size: 1,
            kind: UniformKind::Float,
        });
        self.define(name, position);
        Ok(())
    }

    fn output(&mut self, args: &mut Args) -> Result {
        self.dvle();
        let name = args.next_word()?;
        let mut kind = args.next_word()?;
        let register = args.word();
        args.end()?;
        let name = match name {
            b"-" => None,
            _ => Some(identifier(name)?),
        };

        let mut fixed = None;
        let mut components = DEFAULT_SOURCE;
        if let Some(text) = register {
            let register = self.register(text, false)?;
            if !(0..self.dvle().max_outputs()).contains(&register.reg) {
                fail!("invalid output register: ", register_name(text));
            }
            fixed = Some(register.reg);
            components = register.swizzle;
        } else if let Some(dot) = kind.iter().position(|&c| c == b'.') {
            let Some(parsed) = swizzle(&kind[dot + 1..]) else {
                fail!("invalid output mask: ", &kind[dot + 1..]);
            };
            components = parsed;
            kind = &kind[..dot];
        }

        let mask = self.component_mask(components, false);
        let Some(kind) = OutputType::parse(kind) else {
            fail!("invalid output type: ", kind);
        };
        let dvle = self.dvle();
        let register = match fixed {
            Some(register) => {
                // Registers from o8 on share these bits with o0 to o7, as in picasso.
                if dvle.used_components & mask.wrapping_shl(4 * register as u32) != 0 {
                    fail!("this output collides with another one previously defined");
                }
                Some(register)
            }
            None => dvle.free_output(),
        };
        let output_count = dvle.outputs.len();
        let Some(register) = register.filter(|_| output_count < 16) else {
            fail!("too many outputs");
        };
        if let Some(name) = name {
            self.unused_name(name)?;
        }
        if register >= 7 && kind != OutputType::Dummy {
            let register = register.to_string();
            fail!("this register (o", register, ") can only be a dummy output");
        }

        let dvle = self.dvle();
        dvle.outputs.push(Output {
            kind,
            register: register as u16,
            mask: mask as u16,
        });
        dvle.output_mask |= 1 << register;
        dvle.used_components |= mask.wrapping_shl(4 * register as u32);
        if kind == OutputType::Dummy && dvle.uses_geometry_space() {
            dvle.merge = true;
        }
        if let Some(name) = name {
            self.define(name, register);
        }
        Ok(())
    }

    fn entry(&mut self, args: &mut Args) -> Result {
        self.dvle();
        let name = args.next_word()?;
        args.end()?;
        let name = identifier(name)?.to_vec();
        self.dvle().entry = name;
        Ok(())
    }

    fn no_dvle(&mut self, args: &mut Args) -> Result {
        self.dvle();
        args.end()?;
        self.dvle().skip = true;
        Ok(())
    }

    fn float_uniform(&mut self, name: &[u8]) -> Result<i32> {
        let register = self.register(name, false)?.reg;
        if !(0x20..0x80).contains(&register) {
            fail!("invalid float uniform register: ", register_name(name));
        }
        Ok(register)
    }

    fn geometry(&mut self, args: &mut Args) -> Result {
        self.dvle();
        let Some(mode) = args.word() else {
            let dvle = self.dvle();
            dvle.geometry = true;
            dvle.compatible_geometry = true;
            return Ok(());
        };
        let dvle = self.dvle();
        if dvle.geometry {
            fail!(".gsh had already been used");
        }
        if !dvle.constants.is_empty() || !dvle.uniforms.is_empty() || dvle.output_mask != 0 {
            fail!(".gsh must be used before any constant, uniform or output is declared");
        }
        let is = |n: &str| mode.eq_ignore_ascii_case(n.as_bytes());
        let kind = match () {
            _ if is("point") => 0,
            _ if is("variable") || is("subdivision") => 1,
            _ if is("fixed") || is("particle") => 2,
            _ => fail!("invalid geometry shader mode: ", mode),
        };
        dvle.geometry = true;

        let first_free = args.next_word()?;
        let first_free = self.float_uniform(first_free)?;
        self.allocators[1].start_geometry(first_free);

        let mut geometry = Geometry {
            kind,
            ..Geometry::default()
        };
        match kind {
            1 => {
                let count = args.next_word()?;
                args.end()?;
                geometry.variable_count = crate::operand::integer(count, 0, 255)? as u8;
            }
            2 => {
                let start_name = args.next_word()?;
                let count = args.next_word()?;
                args.end()?;
                let start = self.register(start_name, false)?.reg;
                geometry.fixed_count = crate::operand::integer(count, 0, 255)? as u8;
                if !(0x20..0x80).contains(&start) {
                    let name = register_name(start_name);
                    fail!("invalid float uniform register: ", name);
                }
                if start >= first_free {
                    let name = register_name(start_name);
                    fail!(
                        "specified location overlaps uniform allocation pool: ",
                        name
                    );
                }
                geometry.fixed_start = (start - 0x20) as u8;
            }
            _ => args.end()?,
        }
        self.dvle().geometry_setup = geometry;
        Ok(())
    }
}
