// SPDX-License-Identifier: GPL-3.0-or-later
use std::num::{NonZeroU8, NonZeroU32};
fn sine(rate: u32, secs: f32) -> Vec<f32> { (0..(rate as f32 * secs) as usize).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5).collect() }

fn vorbis() -> Vec<u8> {
    let s = sine(44100, 2.0); let mut out = Vec::new();
    let mut b = vorbis_rs::VorbisEncoderBuilder::new_with_serial(NonZeroU32::new(44100).unwrap(), NonZeroU8::new(2).unwrap(), &mut out, 0x5eed);
    b.bitrate_management_strategy(vorbis_rs::VorbisBitrateManagementStrategy::QualityVbr { target_quality: 0.6 });
    let mut e = b.build().unwrap();
    for c in s.chunks(4096) { e.encode_audio_block([c, c]).unwrap(); }
    e.finish().unwrap(); out
}

fn opus() -> Vec<u8> {
    use opusic_c::{Application, Channels, Encoder, SampleRate, Bitrate};
    let s = sine(48000, 2.0);
    let mut e = Encoder::new(Channels::Stereo, SampleRate::Hz48000, Application::Audio).unwrap();
    e.set_bitrate(Bitrate::Value(128_000)).unwrap();
    let mut out = Vec::new(); let mut w = ogg::PacketWriter::new(&mut out);
    let mut head = b"OpusHead".to_vec(); head.extend([1, 2]); head.extend(312u16.to_le_bytes()); head.extend(48000u32.to_le_bytes()); head.extend([0, 0, 0]);
    w.write_packet(head, 7, ogg::PacketWriteEndInfo::EndPage, 0).unwrap();
    let mut tags = b"OpusTags".to_vec(); tags.extend(5u32.to_le_bytes()); tags.extend(b"spike"); tags.extend(0u32.to_le_bytes());
    w.write_packet(tags, 7, ogg::PacketWriteEndInfo::EndPage, 0).unwrap();
    let frames: Vec<Vec<f32>> = s.chunks_exact(960).map(|c| c.iter().flat_map(|&x| [x, x]).collect()).collect();
    let mut buf = vec![0u8; 4000]; let n = frames.len();
    for (i, f) in frames.iter().enumerate() {
        let len = e.encode_float_to_slice(f, &mut buf).unwrap();
        let pkt = buf[..len].to_vec();
        let end = if i + 1 == n { ogg::PacketWriteEndInfo::EndStream } else { ogg::PacketWriteEndInfo::NormalPacket };
        w.write_packet(pkt, 7, end, 312 + (i as u64 + 1) * 960).unwrap();
    }
    drop(w); out
}

fn mp3() -> Vec<u8> {
    use mp3lame_encoder::{Builder, DualPcm, FlushNoGap, Quality, VbrMode};
    let s = sine(44100, 2.0);
    let mut b = Builder::new().unwrap(); b.set_num_channels(2).unwrap(); b.set_sample_rate(44100).unwrap();
    b.set_vbr_mode(VbrMode::Mtrh).unwrap(); b.set_vbr_quality(Quality::Good).unwrap(); b.set_to_write_vbr_tag(true).unwrap();
    let mut e = b.build().unwrap();
    let mut out = Vec::with_capacity(mp3lame_encoder::max_required_buffer_size(s.len()));
    e.encode_to_vec(DualPcm { left: &s, right: &s }, &mut out).unwrap();
    e.flush_to_vec::<FlushNoGap>(&mut out).unwrap(); out
}

fn main() {
    for (name, f) in [("vorbis", vorbis as fn() -> Vec<u8>), ("opus", opus), ("mp3", mp3)] {
        let (a, b) = (f(), f());
        println!("{name}: {} bytes, deterministic={}", a.len(), a == b);
        std::fs::write(format!("out.{name}"), a).unwrap();
    }
}
