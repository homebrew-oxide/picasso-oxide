// SPDX-License-Identifier: MIT
//! The operation numbers of the GPU, in the upper six bits of an instruction.

pub(crate) const ADD: u32 = 0x00;
pub(crate) const DP3: u32 = 0x01;
pub(crate) const DP4: u32 = 0x02;
pub(crate) const DPH: u32 = 0x03;
pub(crate) const DST: u32 = 0x04;
pub(crate) const EX2: u32 = 0x05;
pub(crate) const LG2: u32 = 0x06;
pub(crate) const LITP: u32 = 0x07;
pub(crate) const MUL: u32 = 0x08;
pub(crate) const SGE: u32 = 0x09;
pub(crate) const SLT: u32 = 0x0A;
pub(crate) const FLR: u32 = 0x0B;
pub(crate) const MAX: u32 = 0x0C;
pub(crate) const MIN: u32 = 0x0D;
pub(crate) const RCP: u32 = 0x0E;
pub(crate) const RSQ: u32 = 0x0F;
pub(crate) const MOVA: u32 = 0x12;
pub(crate) const MOV: u32 = 0x13;
pub(crate) const DPHI: u32 = 0x18;
pub(crate) const DSTI: u32 = 0x19;
pub(crate) const SGEI: u32 = 0x1A;
pub(crate) const SLTI: u32 = 0x1B;
pub(crate) const BREAK: u32 = 0x20;
pub(crate) const NOP: u32 = 0x21;
pub(crate) const END: u32 = 0x22;
pub(crate) const BREAKC: u32 = 0x23;
pub(crate) const CALL: u32 = 0x24;
pub(crate) const CALLC: u32 = 0x25;
pub(crate) const CALLU: u32 = 0x26;
pub(crate) const IFU: u32 = 0x27;
pub(crate) const IFC: u32 = 0x28;
pub(crate) const FOR: u32 = 0x29;
pub(crate) const EMIT: u32 = 0x2A;
pub(crate) const SETEMIT: u32 = 0x2B;
pub(crate) const JMPC: u32 = 0x2C;
pub(crate) const JMPU: u32 = 0x2D;
/// Takes the upper five bits only.
pub(crate) const CMP: u32 = 0x2E;
/// Takes the upper three bits only, as does [`MAD`].
pub(crate) const MADI: u32 = 0x30;
pub(crate) const MAD: u32 = 0x38;
