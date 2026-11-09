// SPDX-License-Identifier: GPL-3.0-or-later
//! The few MP4 boxes Symphonia reads but does not apply (ADR 0002): the audio track's edit
//! list (`elst`), its media timescale (`mdhd`) and iTunes' gapless tag (`iTunSMPB`).
//! ISO/IEC 14496-12 §8.2.2, §8.4.2, §8.6.6; the iTunes tag is Apple's public metadata format.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// `moov` larger than this is not parsed (real ones are kilobytes to a few megabytes).
const MAX_MOOV: u64 = 64 << 20;

/// What the container says about the timing of one audio track.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mp4Timing {
    /// The track's media timescale (`mdhd`), normally its output sample rate.
    pub(crate) media_timescale: Option<u32>,
    /// The first non-empty edit: (start in media units, length in movie units, movie
    /// timescale).
    pub(crate) edit: Option<(i64, u64, u32)>,
    /// `iTunSMPB`: (encoder delay, padding, valid frames), in output frames.
    pub(crate) smpb: Option<(u64, u64, u64)>,
}

/// Read the timing of track `track_id` (its `tkhd` ID, as Symphonia numbers tracks).
/// `None` when the file has no readable `moov`.
pub(crate) fn read(path: &Path, track_id: u32) -> Option<Mp4Timing> {
    let moov = find_moov(&mut File::open(path).ok()?)?;
    let movie_timescale = child(&moov, b"mvhd").and_then(timescale)?;
    let mut t = Mp4Timing {
        smpb: child(&moov, b"udta")
            .and_then(|u| child(u, b"meta"))
            .and_then(smpb),
        ..Default::default()
    };
    let trak = boxes(&moov)
        .filter(|(ty, _)| ty == b"trak")
        .map(|(_, b)| b)
        .find(|trak| child(trak, b"tkhd").and_then(tkhd_id) == Some(track_id))?;
    let mdia = child(trak, b"mdia")?;
    t.media_timescale = child(mdia, b"mdhd").and_then(timescale);
    t.edit = child(trak, b"edts")
        .and_then(|e| child(e, b"elst"))
        .and_then(first_edit)
        .map(|(start, len)| (start, len, movie_timescale));
    Some(t)
}

/// Walk the top-level boxes of the file and return the body of `moov`.
fn find_moov(f: &mut File) -> Option<Vec<u8>> {
    let end = f.seek(SeekFrom::End(0)).ok()?;
    let mut pos = 0u64;
    while pos.checked_add(8).is_some_and(|p| p <= end) {
        f.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8]).ok()?;
        let (mut size, mut header) = (u64::from(be32(&h[..4])?), 8);
        if size == 1 {
            f.read_exact(&mut h[8..]).ok()?;
            size = u64::from_be_bytes(h[8..16].try_into().ok()?);
            header = 16;
        } else if size == 0 {
            size = end.saturating_sub(pos);
        }
        if size < header {
            return None;
        }
        if &h[4..8] == b"moov" {
            let len = (size - header).min(end.saturating_sub(pos).saturating_sub(header));
            if len > MAX_MOOV {
                return None;
            }
            let mut body = vec![0; len as usize];
            f.read_exact(&mut body).ok()?;
            return Some(body);
        }
        pos = pos.checked_add(size)?;
    }
    None
}

/// The child boxes of a container body: (type, body).
fn boxes(mut data: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let size = be32(data.get(..4)?)? as usize;
        let ty: [u8; 4] = data.get(4..8)?.try_into().ok()?;
        let (start, size) = match size {
            0 => (8, data.len()),
            1 => (16, usize::try_from(be64(data.get(8..16)?)?).ok()?),
            s => (8, s),
        };
        let body = data.get(start..size)?;
        data = &data[size..];
        Some((ty, body))
    })
}

fn child<'a>(data: &'a [u8], ty: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|(t, _)| t == ty).map(|(_, b)| b)
}

fn be32(b: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(..4)?.try_into().ok()?))
}

fn be64(b: &[u8]) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(..8)?.try_into().ok()?))
}

/// `mvhd` / `mdhd`: version, flags, creation and modification times, then the timescale.
fn timescale(b: &[u8]) -> Option<u32> {
    be32(b.get(if *b.first()? == 1 { 20 } else { 12 }..)?).filter(|&t| t > 0)
}

/// `tkhd`: version, flags, creation and modification times, then the track ID.
fn tkhd_id(b: &[u8]) -> Option<u32> {
    be32(b.get(if *b.first()? == 1 { 20 } else { 12 }..)?)
}

/// The first edit that is not empty (`media_time` = -1) and plays at rate 1:
/// (media_time, segment_duration).
fn first_edit(b: &[u8]) -> Option<(i64, u64)> {
    let v1 = *b.first()? == 1;
    let count = be32(b.get(4..)?)? as usize;
    let size = if v1 { 20 } else { 12 };
    // The count comes from the file: never walk past the body, whatever it claims.
    b.get(8..)?.chunks_exact(size).take(count).find_map(|e| {
        let (dur, time, rate) = if v1 {
            (
                be64(e)?,
                i64::try_from(be64(&e[8..])?).unwrap_or(-1),
                be32(&e[16..])?,
            )
        } else {
            (
                u64::from(be32(e)?),
                i64::from(be32(&e[4..])? as i32),
                be32(&e[8..])?,
            )
        };
        (time >= 0 && rate == 0x0001_0000).then_some((time, dur))
    })
}

/// `meta` → `ilst` → `----` with name `iTunSMPB`: hex fields " 0 delay padding length".
fn smpb(meta: &[u8]) -> Option<(u64, u64, u64)> {
    // ISO `meta` is a full box (4 bytes of version and flags); QuickTime's is not.
    let meta = if meta.get(4..8) == Some(b"hdlr") {
        meta
    } else {
        meta.get(4..)?
    };
    let ilst = child(meta, b"ilst")?;
    let item = boxes(ilst)
        .filter(|(t, _)| t == b"----")
        .find(|(_, b)| child(b, b"name").is_some_and(|n| n.get(4..) == Some(b"iTunSMPB")))?
        .1;
    // `data`: type and locale (8 bytes), then UTF-8 text.
    let text = std::str::from_utf8(child(item, b"data")?.get(8..)?).ok()?;
    let mut f = text
        .split_ascii_whitespace()
        .map(|h| u64::from_str_radix(h, 16).ok());
    let (_, delay, pad, len) = (f.next()?, f.next()??, f.next()??, f.next()??);
    Some((delay, pad, len))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box with a 32-bit size.
    fn bx(ty: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let size = (body.len() as u32 + 8).to_be_bytes();
        [&size[..], ty, body].concat()
    }

    #[test]
    fn edit_list_skips_empty_edits() {
        let mut e = vec![0, 0, 0, 0, 0, 0, 0, 2];
        e.extend([0, 0, 0, 10, 0xff, 0xff, 0xff, 0xff, 0, 1, 0, 0]); // empty edit
        e.extend([0, 0, 0x03, 0xe8, 0, 0, 0x04, 0, 0, 1, 0, 0]); // 1000 @ 1024
        assert_eq!(first_edit(&e), Some((1024, 1000)));
    }

    #[test]
    fn smpb_parses_itunes_gapless_info() {
        let text = b" 00000000 00000840 000001CA 0000000000075300 00000000";
        let mut data = vec![0, 0, 0, 1, 0, 0, 0, 0];
        data.extend(text);
        let name = [&[0u8, 0, 0, 0][..], b"iTunSMPB"].concat();
        let item = [
            bx(b"mean", b"\0\0\0\0com.apple.iTunes"),
            bx(b"name", &name),
            bx(b"data", &data),
        ]
        .concat();
        let meta = [&[0u8, 0, 0, 0][..], &bx(b"ilst", &bx(b"----", &item))].concat();
        assert_eq!(smpb(&meta), Some((2112, 458, 480_000)));
    }

    #[test]
    fn huge_box_sizes_do_not_panic_or_hang() {
        // A 64-bit size of u64::MAX, then of u64::MAX - 7, in a child list.
        for size in [u64::MAX, u64::MAX - 7, 1 << 63] {
            let mut b = vec![0, 0, 0, 1];
            b.extend(b"moov");
            b.extend(size.to_be_bytes());
            assert_eq!(boxes(&b).count(), 0);
            let path = std::env::temp_dir().join(format!("slowdown-mp4-{size}-{}", line!()));
            std::fs::write(&path, &b).expect("test file");
            assert!(read(&path, 1).is_none());
            let _ = std::fs::remove_file(&path);
        }
        // `pos + 8` near u64::MAX cannot be reached with a real file, but a size that
        // pushes `pos` there must end the walk.
        let mut b = bx(b"ftyp", b"isom");
        b.extend([0, 0, 0, 1]);
        b.extend(b"free");
        b.extend((u64::MAX - 4).to_be_bytes());
        let path = std::env::temp_dir().join(format!("slowdown-mp4-{}", line!()));
        std::fs::write(&path, &b).expect("test file");
        assert!(read(&path, 1).is_none());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn elst_count_is_bounded_by_the_body() {
        // entry_count 0xFFFFFFFF with room for one unusable entry: returns at once.
        let mut e = vec![0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff];
        e.extend([0, 0, 0, 10, 0xff, 0xff, 0xff, 0xff, 0, 1, 0, 0]);
        assert_eq!(first_edit(&e), None);
        // Version 1 with a negative 64-bit media time and a truncated entry.
        let mut e = vec![1, 0, 0, 0, 0xff, 0xff, 0xff, 0xff];
        e.extend([0xff; 8 + 8 + 4]);
        e.extend([0; 7]);
        assert_eq!(first_edit(&e), None);
        // A huge media_time is returned as is; the trim layer bounds it.
        let mut e = vec![0, 0, 0, 0, 0, 0, 0, 1];
        e.extend([0, 0, 0, 10, 0x7f, 0xff, 0xff, 0xff, 0, 1, 0, 0]);
        assert_eq!(first_edit(&e), Some((0x7fff_ffff, 10)));
        assert_eq!(first_edit(&[0, 0, 0]), None);
        assert_eq!(first_edit(&[]), None);
    }

    #[test]
    fn smpb_with_huge_or_truncated_fields() {
        let data = |text: &[u8]| {
            let mut d = vec![0, 0, 0, 1, 0, 0, 0, 0];
            d.extend(text);
            let name = [&[0u8, 0, 0, 0][..], b"iTunSMPB"].concat();
            let item = [bx(b"name", &name), bx(b"data", &d)].concat();
            [&[0u8, 0, 0, 0][..], &bx(b"ilst", &bx(b"----", &item))].concat()
        };
        assert_eq!(
            smpb(&data(b" 0 ffffffff 0 ffffffffffffffff")),
            Some((0xffff_ffff, 0, u64::MAX))
        );
        assert_eq!(smpb(&data(b" 0 ffffffff")), None);
        assert_eq!(smpb(&data(b" 0 zz 0 0")), None);
        assert_eq!(smpb(&[0, 0, 0, 0, 0, 0, 0, 20, b'i']), None);
    }
}
