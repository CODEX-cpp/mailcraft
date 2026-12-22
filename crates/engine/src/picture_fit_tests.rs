// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Telling a moving GIF from a still one never draws a frame: a tiny GIF that declares a vast screen
//! costs nothing to put in a message.

use std::time::{Duration, Instant};

use image::ImageEncoder as _;

use mailcraft_time::{Date, DateTime};
use serde_json::json;

use super::{fit, gif_frames};
use crate::{Session, sample};

/// A GIF89a with a `side` × `side` screen and `frames` frames of 1 × 1 pixel, each with a delay.
fn vast_gif(side: u16, frames: usize) -> Vec<u8> {
    let [lo, hi] = side.to_le_bytes();
    let mut g = b"GIF89a".to_vec();
    g.extend_from_slice(&[lo, hi, lo, hi, 0x80, 0, 0]);
    g.extend_from_slice(&[0, 0, 0, 255, 255, 255]);
    for _ in 0..frames {
        g.extend_from_slice(&[0x21, 0xF9, 4, 0, 10, 0, 0, 0]);
        g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 1, 0, 1, 0, 0]);
        // LZW, minimum code size 2: clear, pixel 0, end.
        g.extend_from_slice(&[2, 2, 0x44, 0x01, 0]);
    }
    g.push(0x3B);
    g
}

/// A GIF `w` × `h` of `frames` frames, each a different flat colour.
fn real_gif(w: u32, h: u32, frames: u8) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = image::codecs::gif::GifEncoder::new(&mut out);
        for i in 0..frames {
            let img = image::RgbaImage::from_pixel(w, h, image::Rgba([i.wrapping_mul(80), 40, 200, 255]));
            enc.encode_frame(image::Frame::from_parts(img, 0, 0, image::Delay::from_numer_denom_ms(100, 1))).unwrap();
        }
    }
    out
}

fn session() -> Session {
    let now = DateTime::new(Date::new(2026, 10, 14).unwrap(), 16, 0, 0).unwrap().to_timestamp(0);
    let mut s = Session::at(sample::mailbox(now, 0), now, 0);
    s.run("mail.new", &json!({"to": "maya@lumen.example", "subject": "Plan"})).unwrap();
    s
}

fn b64(bytes: &[u8]) -> String {
    mailcraft_charset::base64::STANDARD.encode(bytes)
}

#[test]
fn a_tiny_gif_declaring_a_vast_screen_goes_in_as_it_is_without_drawing_its_frames() {
    let gif = vast_gif(16_384, 2);
    assert_eq!(gif.len(), 66);
    let mut s = session();
    let started = Instant::now();
    s.run("insert.picture", &json!({"data": b64(&gif), "file": "vast.gif"})).unwrap();
    // Drawing its two frames on 16384 × 16384 canvases took 2 GiB and seconds; their headers take
    // neither.
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    let c = s.compose.as_ref().unwrap();
    assert_eq!(c.pictures[0].data.as_slice(), gif.as_slice(), "kept as it is, moving");
}

#[test]
fn frames_are_counted_by_their_headers_whatever_the_screen_and_only_up_to_the_most_asked() {
    assert_eq!(gif_frames(&vast_gif(16_384, 2), 2), 2);
    assert_eq!(gif_frames(&vast_gif(65_535, 500), 2), 2);
    assert_eq!(gif_frames(&vast_gif(65_535, 1), 2), 1);
    assert_eq!(gif_frames(b"GIF89a", 2), 0);
    assert_eq!(gif_frames(b"not a picture", 2), 0);
    // Cut off in the second frame: one frame is all that can be read.
    let mut cut = vast_gif(100, 2);
    cut.truncate(cut.len() - 6);
    assert_eq!(gif_frames(&cut, 2), 1);
    // A still one with a vast screen is not decoded either: its canvas is over the cap.
    let started = Instant::now();
    let still = vast_gif(16_384, 1);
    assert_eq!(fit(still.clone()), Some((still, None)));
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
}

#[test]
fn a_real_two_frame_gif_wider_than_the_page_is_kept_moving() {
    let gif = real_gif(2400, 30, 2);
    assert_eq!(gif_frames(&gif, 2), 2);
    let mut s = session();
    s.run("insert.picture", &json!({"data": b64(&gif), "file": "wave.gif"})).unwrap();
    let p = &s.compose.as_ref().unwrap().pictures[0];
    assert_eq!((p.data.as_slice(), p.mime.as_str()), (gif.as_slice(), "image/gif"));
}

#[test]
fn a_large_still_gif_is_still_made_smaller() {
    let gif = real_gif(2400, 30, 1);
    assert_eq!(gif_frames(&gif, 2), 1);
    let mut s = session();
    s.run("insert.picture", &json!({"data": b64(&gif), "file": "banner.gif"})).unwrap();
    let p = &s.compose.as_ref().unwrap().pictures[0];
    let size = image::ImageReader::new(std::io::Cursor::new(p.data.as_slice())).with_guessed_format().unwrap().into_dimensions().unwrap();
    assert_eq!((size, p.mime.as_str(), p.name.as_str()), ((1920, 24), "image/png", "banner.png"));
}

#[test]
fn a_picture_over_the_cap_too_large_to_decode_is_refused_as_that() {
    let mut gif = vast_gif(16_384, 1);
    gif.resize(6 << 20, 0);
    let mut s = session();
    let e = s.run("insert.picture", &json!({"data": b64(&gif), "file": "vast.gif"})).unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
    assert!(s.compose.as_ref().unwrap().pictures.is_empty());
}

/// A GIF of an 8192 × 8192 screen (all the budget) and one 8191 × 8191 frame one pixel in, which
/// the decoder reads into a buffer of its own before drawing it on the screen.
fn offset_frame_gif() -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = gif::Encoder::new(&mut out, 8192, 8192, &[0, 0, 0, 255, 255, 255]).unwrap();
        let frame = gif::Frame { left: 1, width: 8191, height: 8191, buffer: vec![0u8; 8191 * 8191].into(), ..gif::Frame::default() };
        enc.write_frame(&frame).unwrap();
    }
    out
}

#[test]
fn a_frame_beside_its_screen_gets_only_what_is_left_of_the_budget() {
    let gif = offset_frame_gif();
    assert!(gif.len() < 1 << 20, "{}", gif.len());
    // The screen takes all of it: the frame's own buffer would be a second 256 MiB.
    assert_eq!(fit(gif.clone()), Some((gif, None)));
}

// What a picture takes at its peak is measured in a copy of this test program whose address space
// is limited (`prlimit`, Linux) to what it had plus the budget: going over it aborts that copy.

/// Runs `case` of [`peak_case`] in a copy of this program, its address space limited to what it has
/// plus `budget_mib`.
fn within(case: &str, budget_mib: u64) {
    if !cfg!(target_os = "linux") || std::process::Command::new("prlimit").arg("--version").output().is_err() {
        eprintln!("no prlimit here: {case} not measured");
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "picture_fit::picture_fit_tests::peak_case", "--ignored", "--test-threads=1", "--nocapture"])
        .env("MAILCRAFT_PEAK_CASE", case)
        .env("MAILCRAFT_PEAK_MIB", budget_mib.to_string())
        .env("MALLOC_ARENA_MAX", "1")
        .output()
        .unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("peak case done"), "{case}: {:?}\n{said}", out.status);
}

/// This copy's address space now, in bytes.
fn address_space() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("VmSize:")).unwrap();
    line.split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() * 1024
}

#[test]
#[ignore = "run by `within`, in a copy of this program with a limited address space"]
fn peak_case() {
    let Ok(case) = std::env::var("MAILCRAFT_PEAK_CASE") else { return };
    let budget: u64 = std::env::var("MAILCRAFT_PEAK_MIB").unwrap().parse().unwrap();
    let bytes = match case.as_str() {
        "jpeg" => {
            let mut jpeg = Vec::new();
            let grey = vec![128u8; 16_384 * 16_384];
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 50)
                .write_image(&grey, 16_384, 16_384, image::ExtendedColorType::L8)
                .unwrap();
            jpeg
        }
        "offset" => offset_frame_gif(),
        "moving" => vast_gif(8192, 2),
        _ => panic!("{case}"),
    };
    let limit = address_space() + (budget << 20);
    let set = std::process::Command::new("prlimit").arg(format!("--pid={}", std::process::id())).arg(format!("--as={limit}")).status().unwrap();
    assert!(set.success());
    let fitted = fit(bytes.clone());
    match case.as_str() {
        "jpeg" => assert!(fitted.as_ref().is_some_and(|f| f.1.is_some()), "made smaller"),
        _ => assert_eq!(fitted, Some((bytes, None))),
    }
    println!("peak case done");
}

#[test]
fn a_grey_picture_of_all_the_budget_is_made_smaller_within_it() {
    // 16384 × 16384 grey: 256 MiB decoded; made smaller, it takes little more.
    within("jpeg", 256 + 64);
}

#[test]
fn a_frame_beside_its_screen_stays_within_the_budget() {
    within("offset", 256 + 64);
}

#[test]
fn whether_a_gif_moves_is_told_without_drawing_its_frames() {
    // Two frames drawn on an 8192 × 8192 screen took 512 MiB; their headers take nothing.
    within("moving", 64);
}
