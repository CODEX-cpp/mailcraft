// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! Telling a moving GIF from a still one never draws a frame: a tiny GIF that declares a vast screen
//! costs nothing to put in a message.

use std::time::{Duration, Instant};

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
    assert_eq!(fit(still.clone()), (still, None));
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
