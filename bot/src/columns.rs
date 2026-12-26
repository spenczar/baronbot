//! Training data on disk (docs/03-learned-evaluation.md): records of little-endian f32,
//! stored a column at a time and compressed by the `zstd` command. A column holds like
//! values, many of them whole numbers, so a file packs about ten to one at level 9, where
//! records one after another pack seven to one; level 19 packs 13 to one but takes forty
//! times as long. `learn/data.py` reads these and the plain files written before them.

use std::io::Write as _;
use std::process::{Command, Stdio};

/// The line a file's header gives its layout on, which tells `learn/data.py` to read
/// OUT.f32.zst a column at a time rather than OUT.f32 a record at a time.
pub const LAYOUT: &str = "layout columns\n";

/// Writes `rows`, records of one width, to `path` a column at a time through `zstd -9`.
/// The name should end in .f32.zst.
pub fn write(path: &str, rows: &[&[f32]]) -> Result<(), String> {
    let width = rows.first().map_or(0, |r| r.len());
    assert!(
        rows.iter().all(|r| r.len() == width),
        "records of different widths"
    );
    let mut child = Command::new("zstd")
        .args(["-9", "-T0", "-q", "-f", "-o", path])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("zstd, for {path}: {e}"))?;
    let mut input = child.stdin.take().expect("a pipe to zstd");
    let mut column = Vec::with_capacity(rows.len() * 4);
    for c in 0..width {
        column.clear();
        for r in rows {
            column.extend(r[c].to_le_bytes());
        }
        input
            .write_all(&column)
            .map_err(|e| format!("{path}: {e}"))?;
    }
    drop(input);
    let status = child.wait().map_err(|e| format!("zstd, for {path}: {e}"))?;
    if !status.success() {
        return Err(format!("zstd failed writing {path}"));
    }
    Ok(())
}
