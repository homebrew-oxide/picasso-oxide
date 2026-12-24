// SPDX-License-Identifier: MIT
//! Wrong input. The messages are what picasso 2.7.2 prints.

use picasso::{Severity, assemble};

#[rustfmt::skip]
const CASES: &[(&str, &str)] = &[
    ("mov r0, r1", "e.pica:1: error: instruction outside block"),
    (".proc main\nfoo", "e.pica:2: error: invalid instruction: foo"),
    (".proc main\nmov r16, v0", "e.pica:2: error: invalid temporary register: r16"),
    (".proc main\nmov v0, v0", "e.pica:2: error: unclosed block(s)"),
    (".proc main\nadd r0, v0, v1", "e.pica:2: error: source operands must be different input registers (v0..v15)"),
    (".proc main\nadd r0, c0, c1", "e.pica:2: error: invalid source2 register: c1"),
    (".proc main\nmov r0.xq, v0.k", "e.pica:2: error: invalid swizzling mask: k"),
    (".proc main\nmov r0, c95[1].xyzw", "e.pica:2: error: invalid source1 register: c95"),
    (".proc main\nmov r0, c0[a3 + 1]", "e.pica:2: error: invalid index register: a3"),
    (".proc main\nmov r0", "e.pica:2: error: missing parameter"),
    (".proc main\nend now", "e.pica:2: error: too many parameters"),
    (".proc main\nifc cmp.x && cmp.x", "e.pica:2: error: condition register checked twice"),
    (".proc main\ncall 1x", "e.pica:2: error: invalid target: 1x"),
    (".proc main", "e.pica:1: error: unclosed block(s)"),
    (".proc main\njmpc cmp.x, gone\n.end", "e.pica:3: error: label 'gone' is undefined"),
    (".proc main\ncall gone\n.end", "e.pica:3: error: procedure 'gone' is undefined"),
    (".proc other\n.end\n.fvec a", "e.pica:1: error: entrypoint 'main' is undefined"),
    (".nodvle", "e.pica:1: error: no DVLEs can be generated from the given input file(s)"),
    ("a b:", "e.pica:1: error: invalid label name: a b"),
    (".proc main\nx:\nx:", "e.pica:3: error: duplicate label: x"),
    (".fvec a[97]", "e.pica:1: error: not enough uniform space: a[97]"),
    (".fvec a, a", "e.pica:1: error: identifier already used: a"),
    (".constfa t[]\n.end", "e.pica:2: error: no elements have been specified in array 't'"),
    (".out - dummy\n.gsh point c0", "e.pica:2: error: .gsh must be used before any constant, uniform or output is declared"),
    (".setf c96(0,0,0,0)", "e.pica:1: error: invalid floating-point vector uniform register: c96"),
    (".constf a(1,2,3", "e.pica:1: error: invalid syntax"),
    (".proc main\nmova r0, c0", "e.pica:2: error: invalid destination register for mova: r0"),
    (".proc main\nsetemit 3", "e.pica:2: error: Value out of range (0..2): 3"),
    ("# 40 \"x.c\"\nnope", "x.c:40: error: instruction outside block"),
];

#[test]
fn messages() {
    for &(source, message) in CASES {
        let error = assemble("e.pica", source.as_bytes()).unwrap_err();
        assert_eq!(error.severity, Severity::Error, "{source:?}");
        assert_eq!(error.to_string(), message, "{source:?}");
    }
}

/// picasso fills the whole array before it looks at the space for it.
#[test]
fn huge_array() {
    let error = assemble("e.pica", b".constfa t[2000000000]\n.end").unwrap_err();
    assert_eq!(
        error.to_string(),
        "e.pica:2: error: not enough space for local constant array 't'"
    );
}

#[test]
fn any_bytes() {
    // A generator with a fixed seed, so that a failure repeats.
    let mut state = 0x9E37_79B9_u32;
    let mut random = move |n: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % n
    };
    let pieces: [&[u8]; 24] = [
        b".proc main\n",
        b".end\n",
        b".else\n",
        b"mov ",
        b"mad ",
        b"r0",
        b"c95",
        b"[a0+",
        b"]",
        b".x",
        b", ",
        b"-",
        b" ",
        b"\n",
        b".fvec ",
        b".constfa ",
        b".gsh ",
        b"# ",
        b"(",
        b":",
        b"99999999999",
        b"o9",
        b"ifc cmp.x",
        b"\xFF",
    ];
    for _ in 0..20_000 {
        let mut source = Vec::new();
        for _ in 0..random(30) {
            source.extend_from_slice(pieces[random(pieces.len())]);
        }
        let _ = assemble("fuzz.pica", &source);
    }
}
