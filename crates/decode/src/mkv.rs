// SPDX-License-Identifier: GPL-3.0-or-later
//! Matroska/WebM end padding, which Symphonia parses but drops (ADR 0002): the
//! `DiscardPadding` of the track's last block (Matroska spec, RFC 9559 §5.1.3.5.3), in
//! nanoseconds of decoded audio to cut from that block's end. FFmpeg writes it for Opus and
//! Vorbis.

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

const SEGMENT: u32 = 0x1853_8067;
const CLUSTER: u32 = 0x1F43_B675;
const BLOCK_GROUP: u32 = 0xA0;
const BLOCK: u32 = 0xA1;
const SIMPLE_BLOCK: u32 = 0xA3;
const DISCARD_PADDING: u32 = 0x75A2;

/// A block group being read: where it ends, its track and its padding.
struct Group {
    end: u64,
    track: Option<u64>,
    padding_ns: i64,
}

/// Nanoseconds of padding at the end of track `track`'s last block (0 if none).
/// `None` when the file cannot be scanned.
pub(crate) fn end_padding_ns(path: &Path, track: u32) -> Option<i64> {
    let mut r = BufReader::new(File::open(path).ok()?);
    let len = r.get_ref().metadata().ok()?.len();
    let (mut pos, mut last, mut group) = (0u64, 0i64, None::<Group>);
    let finish = |g: Group, last: &mut i64| {
        if g.track == Some(u64::from(track)) {
            *last = g.padding_ns;
        }
    };
    while pos < len {
        if group.as_ref().is_some_and(|g| pos >= g.end) {
            finish(group.take()?, &mut last);
        }
        let (id, n) = vint(&mut r, true)?;
        let id = u32::try_from(id?).ok()?; // IDs are at most 4 bytes
        let (size, m) = vint(&mut r, false)?;
        pos += n + m;
        match id {
            // Containers: read their children in place (also handles unknown sizes).
            SEGMENT | CLUSTER => continue,
            BLOCK_GROUP => {
                if let Some(g) = group.take() {
                    finish(g, &mut last);
                }
                group = Some(Group {
                    end: pos.checked_add(size?)?,
                    track: None,
                    padding_ns: 0,
                });
                continue;
            }
            BLOCK | SIMPLE_BLOCK => {
                let (t, k) = vint(&mut r, false)?;
                match (id, group.as_mut()) {
                    (BLOCK, Some(g)) => g.track = t,
                    _ if t == Some(u64::from(track)) => last = 0,
                    _ => {}
                }
                r.seek_relative(i64::try_from(size?.checked_sub(k)?).ok()?)
                    .ok()?;
            }
            DISCARD_PADDING => {
                let size = size?;
                let mut b = [0u8; 8];
                r.read_exact(b.get_mut(..usize::try_from(size).ok()?)?)
                    .ok()?;
                // Big-endian two's complement, sign-extended from `size` bytes.
                let v = i64::from_be_bytes(b) >> (64 - 8 * size.max(1));
                if let Some(g) = group.as_mut() {
                    g.padding_ns = v;
                }
            }
            _ => {
                // An element past the end of the file is malformed. Checked here because
                // lseek past the end succeeds on some filesystems (tmpfs) and fails on others.
                if size? > len.saturating_sub(pos) {
                    return None;
                }
                r.seek_relative(i64::try_from(size?).ok()?).ok()?;
            }
        }
        pos = pos.checked_add(size?)?;
    }
    if let Some(g) = group {
        finish(g, &mut last);
    }
    Some(last)
}

/// An EBML variable-length integer: (value, bytes read). An element ID keeps its length
/// marker; a size of all ones ("unknown") is `None`.
fn vint(r: &mut impl Read, keep_marker: bool) -> Option<(Option<u64>, u64)> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b).ok()?;
    let n = b[0].leading_zeros() + 1;
    if n > 8 {
        return None;
    }
    let mask = 0xffu64 >> n; // the value bits of the first byte
    let first = u64::from(b[0]);
    let mut v = if keep_marker { first } else { first & mask };
    let mut all_ones = first & mask == mask;
    for _ in 1..n {
        r.read_exact(&mut b).ok()?;
        v = (v << 8) | u64::from(b[0]);
        all_ones &= b[0] == 0xff;
    }
    Some(((keep_marker || !all_ones).then_some(v), u64::from(n)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vints() {
        let read = |b: &[u8], id| vint(&mut &b[..], id);
        assert_eq!(read(&[0x81], false), Some((Some(1), 1)));
        assert_eq!(read(&[0x40, 0x02], false), Some((Some(2), 2)));
        assert_eq!(read(&[0xff], false), Some((None, 1)), "unknown size");
        assert_eq!(
            read(&[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], false).map(|v| v.0),
            Some(None)
        );
        assert_eq!(
            read(&[0x1F, 0x43, 0xB6, 0x75], true),
            Some((Some(u64::from(CLUSTER)), 4))
        );
        assert_eq!(read(&[0x00], false), None);
    }

    fn scan(bytes: &[u8]) -> Option<i64> {
        let path = std::env::temp_dir().join(format!(
            "slowdown-mkv-{}-{:x}",
            std::process::id(),
            bytes
                .iter()
                .fold(0u64, |h, &b| h.wrapping_mul(31).wrapping_add(b.into()))
        ));
        std::fs::write(&path, bytes).expect("test file");
        let r = end_padding_ns(&path, 1);
        let _ = std::fs::remove_file(&path);
        r
    }

    /// Segment (unknown size) > Cluster (unknown size) > BlockGroup { Block, DiscardPadding }.
    fn stream(padding: &[u8]) -> Vec<u8> {
        let mut b = vec![0x18, 0x53, 0x80, 0x67, 0xff, 0x1F, 0x43, 0xB6, 0x75, 0xff];
        let block = [0x81, 0, 0, 0x80, 1, 2];
        let mut g = vec![0xA1, 0x80 | block.len() as u8];
        g.extend(block);
        g.extend([0x75, 0xA2, 0x80 | padding.len() as u8]);
        g.extend(padding);
        b.extend([0xA0, 0x80 | g.len() as u8]);
        b.extend(g);
        b
    }

    #[test]
    fn discard_padding_extremes() {
        assert_eq!(
            scan(&stream(&[0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff])),
            Some(i64::MAX)
        );
        assert_eq!(scan(&stream(&[0x80, 0, 0, 0, 0, 0, 0, 0])), Some(i64::MIN));
        assert_eq!(scan(&stream(&[0x01, 0x02])), Some(0x102));
        // A 9-byte value does not fit: stop, no panic.
        assert_eq!(scan(&stream(&[0; 9])), None);
    }

    #[test]
    fn malformed_streams_end_quickly() {
        // Huge element sizes, truncated headers and bodies, empty input.
        let huge = [
            0x1F, 0x43, 0xB6, 0x75, 0x01, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe,
        ];
        assert_eq!(scan(&huge), Some(0));
        let skip = [
            0xEC, 0x01, 0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xfe, 1, 2,
        ];
        assert_eq!(scan(&skip), None);
        let mut cut = stream(&[1, 2]);
        cut.truncate(cut.len() - 3);
        let _ = scan(&cut);
        assert_eq!(scan(&[]), Some(0));
        assert_eq!(scan(&[0x1A]), None);
    }
}
