use super::*;
use super::super::late_audio_tests::FileServer;
use nj_base::checkpoint::NoCheckpoint;
use std::ffi::CString;
use std::io::Write;
use std::process::{Command, Stdio};

struct TestFile(std::path::PathBuf);

impl Drop for TestFile {
    fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); }
}

fn reference(width: Width, channels: u8) -> Vec<u8> {
    let mut bytes = Vec::new();
    for i in 0..10_003i32 {
        let left = i.wrapping_mul(3_507_661) ^ i.rotate_left(17);
        let right = left.rotate_right(11).wrapping_neg();
        for value in [left, right].into_iter().take(usize::from(channels)) {
            match width {
                Width::S16 => bytes.extend_from_slice(&((value >> 16) as i16).to_le_bytes()),
                Width::S32 => bytes.extend_from_slice(&(value & !255).to_le_bytes()),
            }
        }
    }
    bytes
}

fn make_flac(pcm: &[u8], width: Width, rate: u32, channels: u8) -> TestFile {
    let format = match width { Width::S16 => "s16le", Width::S32 => "s32le" };
    let bits = match width { Width::S16 => "16", Width::S32 => "24" };
    let path = TestFile(std::env::temp_dir().join(format!(
        "jellynative-lossless-flac-{}-{bits}-{channels}.flac", std::process::id()
    )));
    let mut encoder = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-f", format, "-ar"])
        .arg(rate.to_string())
        .arg("-ac")
        .arg(channels.to_string())
        .args(["-i", "pipe:0", "-bits_per_raw_sample", bits, "-c:a", "flac"])
        .arg(&path.0)
        .stdin(Stdio::piped())
        .spawn().expect("ffmpeg writes the original FLAC fixture");
    encoder.stdin.take().unwrap().write_all(pcm).unwrap();
    assert!(encoder.wait().unwrap().success());
    path
}

/// Exercise curl, custom AVIO and the bundled decoder with mono and stereo
/// originals. Compare every PCM byte, including the final partial FLAC block.
#[test]
#[ignore = "requires bundled host FFmpeg and the ffmpeg fixture encoder"]
fn original_flac_preserves_every_pcm_sample() {
    let _guard = nj_base::testlock::serial();
    super::super::image_subtitle_tests::bind_host_ffmpeg();
    // The test binder validates the bundled majors without running app startup.
    // Mirror startup's successful ABI check for the scoped media test.
    struct RestoreAbi(bool);
    impl Drop for RestoreAbi {
        fn drop(&mut self) {
            ABI_OK.store(self.0, std::sync::atomic::Ordering::Relaxed);
        }
    }
    let _abi = RestoreAbi(ABI_OK.swap(true, std::sync::atomic::Ordering::Relaxed));
    assert!(nj_net::net::curl_ready(), "the original audio transport requires libcurl");
    for (width, rate, bits) in [(Width::S16, 44_100, 16), (Width::S32, 96_000, 24)] {
        for channels in [1, 2] {
            let label = format!("{bits}-bit FLAC at {rate} Hz with {channels} channel(s)");
            let mut expected = reference(width, channels);
            let path = make_flac(&expected, width, rate, channels);
            let server = FileServer::start(&path.0);
            let url = format!("http://127.0.0.1:{}/Audio/1/stream?static=true", server.port);
            let mut checkpoint = NoCheckpoint;
            let (reservation, _) = crate::curlio::reserve_private_transfer().unwrap();
            let mut stream = Input::open(&url, reservation, &mut checkpoint)
                .unwrap_or_else(|error| panic!("open {label}: {error:?}"));
            assert_eq!(stream.spec(), Spec { codec: Codec::Flac, rate, channels, bits, width });
            if cfg!(target_endian = "big") {
                for sample in expected.chunks_exact_mut(width.bytes()) { sample.reverse(); }
            }
            let mut decoded = Vec::new();
            while stream.advance(|block| {
                decoded.extend_from_slice(block);
                Ok(())
            }).unwrap() {}
            assert_eq!(decoded.len(), expected.len(), "PCM length for {label}");
            let mismatch = decoded.iter().zip(&expected).position(|(a, b)| a != b);
            assert_eq!(mismatch, None, "first PCM byte mismatch for {label}");
            // The same original stream must remain byte-identical after a
            // backward seek from EOF, including a partial first decoded frame.
            assert!(stream.can_seek(), "seekable original failed for {label}: origin={:?}, time_base={}/{}, size={:?}", stream.origin_samples, stream.time_base.num, stream.time_base.den, stream.remote.as_ref().map(|remote| remote.transport.size()));
            let seek_ms = 50;
            stream.seek_ms(seek_ms).unwrap_or_else(|error| panic!("seek {label}: {error:?}"));
            let mut suffix = Vec::new();
            while stream.advance(|block| {
                suffix.extend_from_slice(block);
                Ok(())
            }).unwrap() {}
            assert_eq!(stream.take_landed_ms(), Some(seek_ms), "seek landing for {label}");
            let offset = (u64::from(rate) * seek_ms / 1000) as usize * stream.spec().frame_bytes();
            assert!(suffix == expected[offset..], "seek changed original PCM for {label}");

        }
    }
}

#[test]
#[ignore = "requires bundled host FFmpeg and the ffmpeg fixture encoder"]
fn original_music_formats_decode_at_the_native_sample_rate() {
    let _guard = nj_base::testlock::serial();
    super::super::image_subtitle_tests::bind_host_ffmpeg();
    let cases = [
        ("m4a", "aac", Codec::Aac),
        ("mp3", "libmp3lame", Codec::Mp3),
        ("opus", "libopus", Codec::Opus),
        ("ogg", "libvorbis", Codec::Vorbis),
        ("m4a", "alac", Codec::Alac),
        ("wav", "pcm_s24le", Codec::Pcm),
    ];
    for (ext, encode, codec) in cases {
        let path = TestFile(std::env::temp_dir().join(format!(
            "jellynative-original-audio-{}-{encode}.{ext}", std::process::id()
        )));
        let result = Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                "sine=frequency=997:sample_rate=48000:duration=0.25",
                "-ac", "2", "-c:a", encode])
            .arg(&path.0).status().expect("ffmpeg writes the original audio fixture");
        assert!(result.success(), "{encode}");
        let name = CString::new(path.0.as_os_str().as_encoded_bytes()).unwrap();
        let mut input = Input::file(&name).unwrap_or_else(|error| panic!("{encode}: {error:?}"));
        let spec = input.spec();
        assert_eq!((spec.codec, spec.rate, spec.channels), (codec, 48_000, 2), "{encode}");
        let mut samples = 0usize;
        let mut audible = false;
        while input.advance(|pcm| {
            assert_eq!(pcm.len() % spec.frame_bytes(), 0, "{encode}");
            samples += pcm.len() / spec.frame_bytes();
            audible |= pcm.iter().any(|byte| *byte != 0);
            Ok(())
        }).unwrap() {}
        assert!(samples >= 11_000 && audible, "{encode}: original fixture samples reach PCM");
    }
}
