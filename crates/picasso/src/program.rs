// SPDX-License-Identifier: MIT
//! The assembled program and its two output files.

use crate::num::f32_to_f24;

/// The register file that a uniform is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UniformKind {
    Bool,
    Int,
    Float,
}

/// A named register range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Uniform {
    pub name: Vec<u8>,
    /// The register in the numbering of the instructions: inputs from 0x00,
    /// float uniforms from 0x20, integer uniforms from 0x80, booleans from 0x88.
    pub position: i32,
    pub size: i32,
    pub kind: UniformKind,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Value {
    Float([f32; 4]),
    Int([u8; 4]),
    Bool(bool),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Constant {
    pub register: i32,
    pub value: Value,
}

/// What an output register carries to the next stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputType {
    Position = 0,
    NormalQuaternion = 1,
    Color = 2,
    TexCoord0 = 3,
    TexCoord0W = 4,
    TexCoord1 = 5,
    TexCoord2 = 6,
    View = 8,
    Dummy = 9,
}

impl OutputType {
    pub fn parse(name: &[u8]) -> Option<Self> {
        const NAMES: [(&str, OutputType); 16] = [
            ("pos", OutputType::Position),
            ("position", OutputType::Position),
            ("nquat", OutputType::NormalQuaternion),
            ("normalquat", OutputType::NormalQuaternion),
            ("clr", OutputType::Color),
            ("color", OutputType::Color),
            ("tcoord0", OutputType::TexCoord0),
            ("texcoord0", OutputType::TexCoord0),
            ("tcoord0w", OutputType::TexCoord0W),
            ("texcoord0w", OutputType::TexCoord0W),
            ("tcoord1", OutputType::TexCoord1),
            ("texcoord1", OutputType::TexCoord1),
            ("tcoord2", OutputType::TexCoord2),
            ("texcoord2", OutputType::TexCoord2),
            ("view", OutputType::View),
            ("dummy", OutputType::Dummy),
        ];
        NAMES
            .iter()
            .find(|(n, _)| name.eq_ignore_ascii_case(n.as_bytes()))
            .map(|&(_, kind)| kind)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Output {
    pub kind: OutputType,
    pub register: u16,
    pub mask: u16,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Geometry {
    pub kind: u8,
    pub fixed_start: u8,
    pub variable_count: u8,
    pub fixed_count: u8,
}

/// One entry point with its tables, from one source file.
#[derive(Clone, Debug)]
pub(crate) struct Dvle {
    pub file: Vec<u8>,
    pub entry: Vec<u8>,
    pub start: u32,
    pub end: u32,
    /// `.nodvle`: the file only holds code for others.
    pub skip: bool,
    pub geometry: bool,
    /// A geometry shader that shares the uniform space of vertex shaders.
    pub compatible_geometry: bool,
    pub merge: bool,
    pub input_mask: u16,
    pub output_mask: u16,
    pub geometry_setup: Geometry,
    pub uniforms: Vec<Uniform>,
    pub constants: Vec<Constant>,
    pub outputs: Vec<Output>,
    pub used_components: u32,
}

impl Dvle {
    pub fn new(file: &[u8]) -> Self {
        Self {
            file: file.to_vec(),
            entry: b"main".to_vec(),
            start: 0,
            end: 0,
            skip: false,
            geometry: false,
            compatible_geometry: false,
            merge: false,
            input_mask: 0,
            output_mask: 0,
            geometry_setup: Geometry::default(),
            uniforms: Vec::new(),
            constants: Vec::new(),
            outputs: Vec::new(),
            used_components: 0,
        }
    }

    pub fn uses_geometry_space(&self) -> bool {
        self.geometry && !self.compatible_geometry
    }

    pub fn max_outputs(&self) -> i32 {
        if self.geometry { 7 } else { 16 }
    }

    pub fn free_input(&self) -> Option<i32> {
        (0..16).find(|i| self.input_mask & 1 << i == 0)
    }

    pub fn free_output(&self) -> Option<i32> {
        (0..self.max_outputs()).find(|i| self.output_mask & 1 << i == 0)
    }

    fn symbol_bytes(&self) -> usize {
        self.uniforms.iter().map(|u| u.name.len() + 1).sum()
    }

    fn size(&self) -> usize {
        let tables = 0x40 + self.constants.len() * 20 + self.outputs.len() * 8;
        (tables + self.uniforms.len() * 8 + self.symbol_bytes()).next_multiple_of(4)
    }

    fn write(&self, out: &mut Vec<u8>) {
        // The table lists uniforms by register.
        let mut uniforms: Vec<&Uniform> = self.uniforms.iter().collect();
        uniforms.sort_by_key(|u| u.position);

        let start = out.len();
        out.extend_from_slice(b"DVLE");
        half(out, 0x1002);
        out.push(u8::from(self.geometry));
        out.push(u8::from(self.merge));
        word(out, self.start);
        word(out, self.end);
        half(out, self.input_mask);
        half(out, self.output_mask);
        let geometry = self.geometry_setup;
        out.extend_from_slice(&[
            geometry.kind,
            geometry.fixed_start,
            geometry.variable_count,
            geometry.fixed_count,
        ]);
        let mut offset = 0x40;
        // Constants, labels (never written), outputs, uniforms and symbols.
        for (count, entry) in [
            (self.constants.len(), 20),
            (0, 0),
            (self.outputs.len(), 8),
            (uniforms.len(), 8),
            (self.symbol_bytes(), 1),
        ] {
            word(out, offset as u32);
            word(out, count as u32);
            offset += count * entry;
        }

        for constant in &self.constants {
            match constant.value {
                Value::Float(values) => {
                    half(out, UniformKind::Float as u16);
                    half(out, (constant.register - 0x20) as u16);
                    for value in values {
                        word(out, f32_to_f24(value));
                    }
                }
                Value::Int(values) => {
                    half(out, UniformKind::Int as u16);
                    half(out, (constant.register - 0x80) as u16);
                    out.extend_from_slice(&values);
                    out.extend_from_slice(&[0; 12]);
                }
                Value::Bool(value) => {
                    half(out, UniformKind::Bool as u16);
                    half(out, (constant.register - 0x88) as u16);
                    word(out, value.into());
                    out.extend_from_slice(&[0; 12]);
                }
            }
        }
        for output in &self.outputs {
            half(out, output.kind as u16);
            half(out, output.register);
            word(out, output.mask.into());
        }
        let mut symbol = 0;
        for uniform in &uniforms {
            word(out, symbol);
            symbol += uniform.name.len() as u32 + 1;
            let mut position = uniform.position;
            if position >= 0x20 {
                position -= 0x10;
            }
            half(out, position as u16);
            half(out, (position + uniform.size - 1) as u16);
        }
        for uniform in &uniforms {
            // `$` stands for `.` in the names of struct members.
            out.extend(
                uniform
                    .name
                    .iter()
                    .map(|&c| if c == b'$' { b'.' } else { c }),
            );
            out.push(0);
        }
        debug_assert!(out.len() - start <= self.size());
        out.resize(out.len().next_multiple_of(4), 0);
    }
}

fn half(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn word(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

/// A linked program: the code, its operand descriptors and the entry points.
#[derive(Debug)]
pub struct Program {
    pub(crate) code: Vec<u32>,
    pub(crate) opdescs: Vec<u32>,
    pub(crate) dvles: Vec<Dvle>,
    pub(crate) uniforms: Vec<Uniform>,
}

impl Program {
    /// The instructions of all entry points.
    pub fn code(&self) -> &[u32] {
        &self.code
    }

    /// The operand descriptor table.
    pub fn operand_descriptors(&self) -> &[u32] {
        &self.opdescs
    }

    /// The uniforms that the header file lists.
    pub fn uniforms(&self) -> &[Uniform] {
        &self.uniforms
    }

    /// The bytes of the `.shbin` file.
    pub fn shbin(&self) -> Vec<u8> {
        let dvles: Vec<&Dvle> = self.dvles.iter().filter(|d| !d.skip).collect();
        let code_size = self.code.len() * 4;
        let dvlp_size = 40 + code_size + self.opdescs.len() * 8;
        let mut out = Vec::new();
        out.extend_from_slice(b"DVLB");
        word(&mut out, dvles.len() as u32);
        let mut offset = 8 + dvles.len() * 4 + dvlp_size;
        for dvle in &dvles {
            word(&mut out, offset as u32);
            offset += dvle.size();
        }

        out.extend_from_slice(b"DVLP");
        word(&mut out, 0);
        word(&mut out, 40);
        word(&mut out, self.code.len() as u32);
        word(&mut out, (40 + code_size) as u32);
        word(&mut out, self.opdescs.len() as u32);
        word(&mut out, dvlp_size as u32);
        for _ in 0..3 {
            word(&mut out, 0);
        }
        for &instruction in &self.code {
            word(&mut out, instruction);
        }
        for &opdesc in &self.opdescs {
            word(&mut out, opdesc);
            word(&mut out, 0);
        }
        for dvle in dvles {
            dvle.write(&mut out);
        }
        out
    }

    /// The C header with the registers of the uniforms.
    pub fn header(&self) -> Vec<u8> {
        let mut out = b"// Generated by picasso\n#pragma once\n".to_vec();
        // picasso names every uniform after the kind of the first shader.
        let prefix = match self.dvles.first() {
            Some(dvle) if dvle.geometry => "GSH",
            _ => "VSH",
        };
        for uniform in self.uniforms.iter().filter(|u| !u.name.starts_with(b"_")) {
            let mut define = |kind: &str, rest: String| {
                out.extend_from_slice(format!("#define {prefix}_{kind}_").as_bytes());
                out.extend_from_slice(&uniform.name);
                out.extend_from_slice(rest.as_bytes());
                out.push(b'\n');
            };
            let position = uniform.position;
            match uniform.kind {
                UniformKind::Float => define("FVEC", format!(" 0x{:02X}", position - 0x20)),
                UniformKind::Int => define("IVEC", format!(" 0x{:02X}", position - 0x80)),
                UniformKind::Bool if uniform.size == 1 => {
                    define("FLAG", format!(" BIT({})", position - 0x88));
                }
                UniformKind::Bool => define("FLAG", format!("(_n) BIT({}+(_n))", position - 0x88)),
            }
            define("ULEN", format!(" {}", uniform.size));
        }
        out
    }
}
