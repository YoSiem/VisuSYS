//! Parses a native XML file, a binary archive or a clipboard payload,
//! re-encodes it, checks the result is byte-identical and reports timings.
//!
//! ```text
//! cargo run --release -p visusys-archive --example roundtrip -- <file> [--dump]
//! ```

use std::time::Instant;

use visusys_archive::binary::{self, BinaryArchive};
use visusys_archive::clipboard::{self, ClipboardPayload};
use visusys_archive::xml::XmlDocument;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let path = args.next().ok_or("usage: roundtrip <file> [--dump]")?;
    let dump = args.any(|a| a == "--dump");
    let bytes = std::fs::read(&path)?;
    let t = Instant::now();
    let (kind, out, tree) = if bytes.starts_with(&binary::MAGIC)
        && BinaryArchive::parse(&bytes).is_ok()
    {
        let a = BinaryArchive::parse(&bytes)?;
        let parsed = t.elapsed();
        let out = a.to_bytes()?;
        eprintln!("parse {:.1} ms", parsed.as_secs_f64() * 1000.0);
        ("binary archive", out, a.root.dump())
    } else if bytes.starts_with(&clipboard::DOTNET_MARKER) || bytes.starts_with(&binary::MAGIC) {
        let p = ClipboardPayload::parse(&bytes)?;
        let out = p.to_bytes()?;
        let d = p
            .roots()
            .iter()
            .map(|r| r.dump())
            .collect::<Vec<_>>()
            .join("\n");
        ("clipboard payload", out, d)
    } else {
        let doc = XmlDocument::parse(&bytes)?;
        let parsed = t.elapsed();
        let t2 = Instant::now();
        let out = doc.to_bytes();
        eprintln!(
            "parse {:.1} ms, write {:.1} ms, {} nodes, {} with layout hints",
            parsed.as_secs_f64() * 1000.0,
            t2.elapsed().as_secs_f64() * 1000.0,
            doc.root.count_nodes(),
            doc.root.count_layout_hints()
        );
        ("XML", out, doc.root.dump())
    };
    println!(
        "{kind}: {} bytes, round trip {} ({:.1} ms total)",
        bytes.len(),
        if out == bytes {
            "byte-identical"
        } else {
            "DIFFERENT"
        },
        t.elapsed().as_secs_f64() * 1000.0
    );
    if dump {
        print!("{tree}");
    }
    Ok(())
}
