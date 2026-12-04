//! A module may state why it refused: when `interpret` returns 0, the
//! sandbox asks its optional `interpret_error` export for the reason. The
//! modules here are assembled by hand, so each can misbehave on purpose.

use signer_core::wasm_sandbox::{Sandbox, SandboxError, REFUSAL_REASON_MAX};

/// A module with one page of memory holding `data` at offset 16; `alloc`
/// returns 1024, `interpret` returns `interpret`, and `interpret_error`,
/// when given, returns that pointer.
fn module(interpret: i32, interpret_error: Option<i32>, data: &[u8]) -> Vec<u8> {
    module_at(16, interpret, interpret_error, data)
}

/// Like [`module`], with `data` at offset `at`.
fn module_at(at: i32, interpret: i32, interpret_error: Option<i32>, data: &[u8]) -> Vec<u8> {
    fn leb_u32(mut n: u32, out: &mut Vec<u8>) {
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(byte);
                return;
            }
            out.push(byte | 0x80);
        }
    }
    fn leb_i32(mut n: i32, out: &mut Vec<u8>) {
        loop {
            let byte = (n & 0x7f) as u8;
            n >>= 7;
            let done = (n == 0 && byte & 0x40 == 0) || (n == -1 && byte & 0x40 != 0);
            out.push(if done { byte } else { byte | 0x80 });
            if done {
                return;
            }
        }
    }
    fn section(id: u8, body: Vec<u8>, out: &mut Vec<u8>) {
        out.push(id);
        leb_u32(body.len() as u32, out);
        out.extend(body);
    }
    fn returns(value: i32) -> Vec<u8> {
        let mut body = vec![0x00, 0x41]; // no locals; i32.const
        leb_i32(value, &mut body);
        body.push(0x0b); // end
        let mut out = Vec::new();
        leb_u32(body.len() as u32, &mut out);
        out.extend(body);
        out
    }
    let mut funcs = vec![(0u8, "alloc", 1024), (1, "interpret", interpret)];
    if let Some(ptr) = interpret_error {
        funcs.push((2, "interpret_error", ptr));
    }

    let mut wasm = b"\0asm\x01\0\0\0".to_vec();
    // Types: (i32) -> i32, (i32, i32) -> i32, () -> i32.
    section(
        1,
        vec![
            3, 0x60, 1, 0x7f, 1, 0x7f, 0x60, 2, 0x7f, 0x7f, 1, 0x7f, 0x60, 0, 1, 0x7f,
        ],
        &mut wasm,
    );
    let mut types = vec![funcs.len() as u8];
    types.extend(funcs.iter().map(|f| f.0));
    section(3, types, &mut wasm);
    section(5, vec![1, 0, 1], &mut wasm); // one memory, one page
    let mut exports = vec![funcs.len() as u8 + 1];
    for (name, kind, index) in std::iter::once(("memory", 2u8, 0u8))
        .chain(funcs.iter().enumerate().map(|(i, f)| (f.1, 0, i as u8)))
    {
        exports.push(name.len() as u8);
        exports.extend(name.as_bytes());
        exports.extend([kind, index]);
    }
    section(7, exports, &mut wasm);
    let mut code = vec![funcs.len() as u8];
    for f in &funcs {
        code.extend(returns(f.2));
    }
    section(10, code, &mut wasm);
    let mut segment = vec![1, 0, 0x41]; // one segment, memory 0, at i32.const
    leb_i32(at, &mut segment);
    segment.push(0x0b);
    leb_u32(data.len() as u32, &mut segment);
    segment.extend(data);
    section(11, segment, &mut wasm);
    wasm
}

/// `text` with its 4-byte little-endian length in front.
fn prefixed(text: &[u8]) -> Vec<u8> {
    let mut out = (text.len() as u32).to_le_bytes().to_vec();
    out.extend(text);
    out
}

fn interpret(wasm: &[u8]) -> Result<String, SandboxError> {
    Sandbox::new()
        .unwrap()
        .load_module(wasm)
        .unwrap()
        .interpret(b"payload")
}

#[test]
fn the_hand_built_module_can_answer() {
    // The builder itself works: a module that returns a review.
    let wasm = module(16, None, &prefixed(br#"{"ok":1}"#));
    assert_eq!(interpret(&wasm).unwrap(), r#"{"ok":1}"#);
}

#[test]
fn a_refusal_carries_the_stated_reason() {
    let wasm = module(0, Some(16), &prefixed(b"nested too deep"));
    match interpret(&wasm) {
        Err(SandboxError::Refused(reason)) => assert_eq!(reason, "nested too deep"),
        other => panic!("expected a refusal with its reason, got {other:?}"),
    }
}

#[test]
fn the_reason_is_shown_as_the_error_text() {
    let wasm = module(0, Some(16), &prefixed(b"nested too deep"));
    assert_eq!(interpret(&wasm).unwrap_err().to_string(), "nested too deep");
}

#[test]
fn without_the_export_a_refusal_is_a_null_pointer_as_before() {
    let wasm = module(0, None, &prefixed(b"never read"));
    assert!(matches!(interpret(&wasm), Err(SandboxError::NullPointer)));
}

#[test]
fn a_module_with_no_reason_to_give_is_a_null_pointer() {
    let wasm = module(0, Some(0), &[]);
    assert!(matches!(interpret(&wasm), Err(SandboxError::NullPointer)));
}

#[test]
fn a_reason_is_not_read_when_interpret_succeeds() {
    // interpret_error points at garbage; it must not be consulted.
    let mut data = prefixed(br#"{"ok":1}"#);
    data.extend([0xff; 8]);
    let wasm = module(16, Some(16 + 12), &data);
    assert_eq!(interpret(&wasm).unwrap(), r#"{"ok":1}"#);
}

#[test]
fn a_reason_longer_than_the_bound_is_refused_unread() {
    let long = vec![b'x'; REFUSAL_REASON_MAX + 1];
    let wasm = module(0, Some(16), &prefixed(&long));
    assert!(matches!(
        interpret(&wasm),
        Err(SandboxError::OutputOverflow(n)) if n == REFUSAL_REASON_MAX + 1
    ));
    let exact = vec![b'x'; REFUSAL_REASON_MAX];
    let wasm = module(0, Some(16), &prefixed(&exact));
    assert!(
        matches!(interpret(&wasm), Err(SandboxError::Refused(r)) if r.len() == REFUSAL_REASON_MAX)
    );
}

#[test]
fn a_reason_length_past_the_memory_is_refused_unread() {
    let wasm = module(0, Some(16), &u32::MAX.to_le_bytes());
    assert!(matches!(
        interpret(&wasm),
        Err(SandboxError::OutputOverflow(_))
    ));
}

#[test]
fn a_reason_pointer_outside_the_memory_is_refused_unread() {
    for ptr in [65_534, 65_536, 1 << 30, -1, i32::MIN] {
        let wasm = module(0, Some(ptr), &[]);
        assert!(
            matches!(interpret(&wasm), Err(SandboxError::OutputOverflow(_))),
            "pointer {ptr}"
        );
    }
}

#[test]
fn a_reason_that_is_not_utf8_is_an_error() {
    let wasm = module(0, Some(16), &prefixed(&[0xff, 0xfe]));
    assert!(matches!(
        interpret(&wasm),
        Err(SandboxError::InvalidUtf8(_))
    ));
}

#[test]
fn a_reason_within_the_bound_but_past_the_memory_end_is_refused_unread() {
    // Eight bytes before the end of the page: the length (100, within the
    // bound) is readable, the 100 bytes it announces are not there.
    let end = 65_536;
    let mut data = 100u32.to_le_bytes().to_vec();
    data.extend(b"abcd");
    let wasm = module_at(end - 8, 0, Some(end - 8), &data);
    assert!(matches!(
        interpret(&wasm),
        Err(SandboxError::OutputOverflow(100))
    ));
    // The same place with a length that fits ends exactly at the memory's end.
    let mut data = 4u32.to_le_bytes().to_vec();
    data.extend(b"abcd");
    let wasm = module_at(end - 8, 0, Some(end - 8), &data);
    assert!(matches!(interpret(&wasm), Err(SandboxError::Refused(r)) if r == "abcd"));
}
