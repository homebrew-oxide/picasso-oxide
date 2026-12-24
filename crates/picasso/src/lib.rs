// SPDX-License-Identifier: MIT
//! Shader assembler for the PICA200, the GPU of the Nintendo 3DS.
//!
//! It takes the language of
//! [picasso](https://github.com/devkitPro/picasso) and makes the same `.shbin`
//! and header files, byte for byte.
//!
//! A build script can assemble a shader with [`assemble`] and include the
//! result with `include_bytes!`. Several files that make one program, such as a
//! vertex and a geometry shader, go through one [`Assembler`].

#![forbid(unsafe_code)]

#[macro_use]
mod diagnostic;
mod alloc;
mod args;
mod assembler;
mod directive;
mod instruction;
mod num;
mod opcode;
mod opdesc;
mod operand;
mod program;

pub use assembler::Assembler;
pub use diagnostic::{Diagnostic, Severity};
pub use num::f32_to_f24;
pub use program::{Program, Uniform, UniformKind};

/// Assembles one source file. `name` is for messages. Warnings are dropped;
/// use [`Assembler`] to read them.
pub fn assemble(name: impl AsRef<[u8]>, source: &[u8]) -> Result<Program, Diagnostic> {
    let mut assembler = Assembler::new();
    assembler.add_source(name, source)?;
    assembler.finish()
}
