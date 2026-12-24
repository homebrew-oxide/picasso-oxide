// SPDX-License-Identifier: MIT
//! Reads source files and links them.

use std::collections::{BTreeMap, HashMap};

use crate::alloc::Allocator;
use crate::args::{Args, trim};
use crate::diagnostic::{Diagnostic, Message, Result, Severity};
use crate::num::atoi;
use crate::opdesc::Table;
use crate::program::{Dvle, Program, Uniform};

/// Instructions that fit into the code memory of a vertex shader.
const VERTEX_SHADER_LIMIT: usize = 512;
const BLOCK_LIMIT: usize = 32;

pub(crate) enum Block {
    Proc {
        at: usize,
        name: Vec<u8>,
    },
    Loop {
        at: usize,
    },
    If {
        at: usize,
        else_at: Option<usize>,
    },
    /// `.constfa`.
    Array,
}

/// The `.constfa` array that is open.
#[derive(Default)]
pub(crate) struct Array {
    pub name: Vec<u8>,
    pub size: Option<usize>,
    pub values: Vec<[f32; 4]>,
}

/// Assembles source files into one [`Program`].
///
/// Call [`Assembler::add_source`] for each file, then [`Assembler::finish`].
/// After an error the assembler is of no further use.
///
/// ```
/// let mut assembler = picasso::Assembler::new();
/// let source = b".fvec tint\n.out col color\n.proc main\nmov col, tint\nend\n.end\n";
/// assembler.add_source("tint.v.pica", source)?;
/// let program = assembler.finish()?;
/// assert_eq!(&program.shbin()[..4], b"DVLB");
/// # Ok::<(), picasso::Diagnostic>(())
/// ```
pub struct Assembler {
    auto_nop: bool,
    pub(crate) code: Vec<u32>,
    pub(crate) blocks: Vec<Block>,
    pub(crate) opdescs: Table,
    pub(crate) uniforms: Vec<Uniform>,
    /// Vertex shaders, then geometry shaders with their own uniform space.
    pub(crate) allocators: [Allocator; 2],
    pub(crate) procs: BTreeMap<Vec<u8>, (u32, u32)>,
    calls: Vec<(usize, Vec<u8>)>,
    dvles: Vec<Dvle>,
    pub(crate) array: Array,
    /// The last thing was the end of a loop or condition.
    pub(crate) after_block: bool,

    // Per file.
    labels: HashMap<Vec<u8>, usize>,
    jumps: Vec<(usize, Vec<u8>)>,
    pub(crate) aliases: HashMap<Vec<u8>, i32>,
    current: Option<usize>,
    file: Vec<u8>,
    line: i32,

    diagnostics: Vec<Diagnostic>,
}

pub(crate) fn is_identifier(name: &[u8]) -> bool {
    name.iter().enumerate().all(|(i, &c)| {
        c.is_ascii_alphabetic() || c == b'_' || c == b'$' || i > 0 && c.is_ascii_digit()
    })
}

impl Default for Assembler {
    fn default() -> Self {
        Self::new()
    }
}

impl Assembler {
    pub fn new() -> Self {
        Self {
            auto_nop: true,
            code: Vec::new(),
            blocks: Vec::new(),
            opdescs: Table::default(),
            uniforms: Vec::new(),
            allocators: [Allocator::new(), Allocator::new()],
            procs: BTreeMap::new(),
            calls: Vec::new(),
            dvles: Vec::new(),
            array: Array::default(),
            after_block: false,
            labels: HashMap::new(),
            jumps: Vec::new(),
            aliases: HashMap::new(),
            current: None,
            file: Vec::new(),
            line: 0,
            diagnostics: Vec::new(),
        }
    }

    /// Whether to insert the `nop` that the GPU needs between some
    /// instructions and the end of a block. Without it there is a warning.
    pub fn auto_nop(mut self, enabled: bool) -> Self {
        self.auto_nop = enabled;
        self
    }

    /// The warnings and errors so far, including the one that was returned.
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// Assembles one file. `name` is for messages. A NUL byte ends the source.
    pub fn add_source(
        &mut self,
        name: impl AsRef<[u8]>,
        source: &[u8],
    ) -> std::result::Result<(), Diagnostic> {
        self.file = name.as_ref().to_vec();
        self.line = 1;
        self.allocators[0].next_file();
        self.labels.clear();
        self.jumps.clear();
        self.aliases.clear();
        self.current = None;
        self.assemble(source).map_err(|e| self.fail(e))
    }

    /// Resolves the procedures and entry points of all files.
    pub fn finish(&mut self) -> std::result::Result<Program, Diagnostic> {
        self.link().map_err(|e| self.fail(e))
    }

    pub(crate) fn report(&mut self, severity: Severity, message: Message) {
        self.diagnostics.push(Diagnostic {
            severity,
            file: self.file.clone(),
            line: self.line,
            message: message.0,
        });
    }

    fn fail(&mut self, message: Message) -> Diagnostic {
        self.report(Severity::Error, message);
        self.diagnostics[self.diagnostics.len() - 1].clone()
    }

    fn assemble(&mut self, source: &[u8]) -> Result {
        let end = source.iter().position(|&c| c == 0);
        let source = &source[..end.unwrap_or(source.len())];
        let mut lines = source.split(|&c| c == b'\n').peekable();
        while let Some(text) = lines.next() {
            let keeps_number = self.line(text)?;
            if !keeps_number && lines.peek().is_some() {
                self.line = self.line.wrapping_add(1);
            }
        }
        if !self.blocks.is_empty() {
            fail!("unclosed block(s)");
        }
        for (at, label) in std::mem::take(&mut self.jumps) {
            let Some(&destination) = self.labels.get(&label) else {
                fail!("label '", label, "' is undefined");
            };
            self.patch_destination(at, destination as u32);
        }
        Ok(())
    }

    /// Returns `true` for a line marker, which sets the number of the next line.
    fn line(&mut self, text: &[u8]) -> Result<bool> {
        let comment = text.iter().position(|&c| c == b';');
        let mut line = trim(&text[..comment.unwrap_or(text.len())]);
        while let Some(colon) = line.iter().position(|&c| c == b':') {
            let label = &line[..colon];
            line = trim(&line[colon + 1..]);
            if !is_identifier(label) {
                fail!("invalid label name: ", label);
            }
            if self
                .labels
                .insert(label.to_vec(), self.code.len())
                .is_some()
            {
                fail!("duplicate label: ", label);
            }
        }
        if line.is_empty() {
            return Ok(false);
        }

        // `# 12 "file"`, as a C preprocessor writes it.
        if let Some(marker) = line.strip_prefix(b"#") {
            let marker = trim(marker);
            let space = marker.iter().position(|&c| c == b' ' || c == b'\t');
            let (number, file) = marker.split_at(space.unwrap_or(marker.len()));
            self.line = atoi(number);
            let mut file = trim(file);
            if let Some(quoted) = file.strip_prefix(b"\"") {
                file = quoted.split_last().map_or(quoted, |(_, name)| name);
            }
            // Without a name, picasso would take whatever follows the line.
            if !file.is_empty() {
                self.file = file.to_vec();
            }
            return Ok(true);
        }

        let mut args = Args(line);
        let name = args.raw_word().unwrap_or_default();
        if let Some(directive) = name.strip_prefix(b".") {
            self.directive(directive, &mut args)?;
        } else {
            if self.blocks.is_empty() {
                fail!("instruction outside block");
            }
            self.after_block = false;
            let length = self.code.len();
            if !self.dvle().geometry && length > VERTEX_SHADER_LIMIT {
                let length = length.to_string();
                fail!(
                    "instruction outside vertex shader code memory (max 512 instructions, currently ",
                    length,
                    ")"
                );
            }
            self.instruction(name, &mut args)?;
        }
        Ok(false)
    }

    /// The entry of the current file, made at its first use.
    pub(crate) fn dvle(&mut self) -> &mut Dvle {
        let index = *self.current.get_or_insert_with(|| {
            self.dvles.push(Dvle::new(&self.file));
            self.dvles.len() - 1
        });
        &mut self.dvles[index]
    }

    pub(crate) fn room_for_block(&self) -> Result {
        if self.blocks.len() >= BLOCK_LIMIT {
            fail!("too many nested blocks");
        }
        Ok(())
    }

    pub(crate) fn open(&mut self, block: Block) -> Result {
        self.room_for_block()?;
        self.blocks.push(block);
        Ok(())
    }

    pub(crate) fn padding_nop(&mut self) {
        if self.auto_nop {
            self.code.push(crate::opcode::NOP << 26);
        } else {
            let text = message!("a padding NOP is required here");
            self.report(Severity::Warning, text);
        }
    }

    /// Writes the address field of the flow control instruction at `at`.
    pub(crate) fn patch_destination(&mut self, at: usize, destination: u32) {
        self.code[at] = self.code[at] & !(0xFFF << 10) | destination << 10;
    }

    pub(crate) fn call_later(&mut self, name: &[u8]) {
        self.calls.push((self.code.len(), name.to_vec()));
    }

    pub(crate) fn jump_later(&mut self, name: &[u8]) {
        self.jumps.push((self.code.len(), name.to_vec()));
    }

    /// The bits of the components that a swizzle names. In a destination, `x`
    /// is the highest bit.
    pub(crate) fn component_mask(&mut self, swizzle: i32, destination: bool) -> u32 {
        let swizzle = swizzle >> 1;
        let mut mask = 0;
        let mut previous = 4;
        for i in 0..4 {
            let component = swizzle >> (i * 2) & 3;
            // Lanes come in reverse order here, so ascending means reordered.
            if component > previous {
                let text = message!("arbitrary swizzling has no effect for destination mask");
                self.report(Severity::Warning, text);
            }
            previous = component;
            mask |= 1
                << if destination {
                    3 - component
                } else {
                    component
                };
        }
        mask
    }

    fn link(&mut self) -> Result<Program> {
        for (at, name) in std::mem::take(&mut self.calls) {
            let Some(&(start, length)) = self.procs.get(&name) else {
                fail!("procedure '", name, "' is undefined");
            };
            self.code[at] = self.code[at] & !0x3F_FFFF | length | start << 10;
        }
        if self.dvles.iter().all(|d| d.skip) {
            fail!("no DVLEs can be generated from the given input file(s)");
        }
        for dvle in self.dvles.iter_mut().filter(|d| !d.skip) {
            let Some(&(start, length)) = self.procs.get(&dvle.entry) else {
                self.file = dvle.file.clone();
                self.line = 1;
                fail!("entrypoint '", dvle.entry, "' is undefined");
            };
            (dvle.start, dvle.end) = (start, start.wrapping_add(length));
            self.file = dvle.file.clone();
            self.line = 1;
        }
        Ok(Program {
            code: std::mem::take(&mut self.code),
            opdescs: self.opdescs.values(),
            dvles: std::mem::take(&mut self.dvles),
            uniforms: std::mem::take(&mut self.uniforms),
        })
    }
}
