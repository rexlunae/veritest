//! Demonstrates structural `#[derive(Arbitrary)]` generation and shrinking.

use veritest::{check_property, render_failure, Arbitrary};

#[derive(Clone, Debug, PartialEq, Eq, Arbitrary)]
struct FrameHeader {
    version: u8,
    payload_len: u16,
}

fn main() {
    let failure = check_property("header_limit", 128, 0xC0FF_EE01, |hdr: FrameHeader| {
        assert!(
            hdr.payload_len < 1024,
            "payload_len {} exceeded limit for v{}",
            hdr.payload_len,
            hdr.version
        );
    });

    match failure {
        Some(f) => {
            println!("{}", render_failure(&f));
            assert_eq!(f.minimal.payload_len, 1024);
        }
        None => panic!("expected header_limit to discover a counterexample"),
    }
}
