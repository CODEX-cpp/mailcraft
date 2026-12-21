// SPDX-FileCopyrightText: MailCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0
//! A picture on the clipboard is taken only within the sides and the decoded size of a picture
//! from the clipboard.

use egui::Event;
use image::ImageEncoder as _;

use super::picture;

fn png(w: u32, h: u32) -> Vec<u8> {
    let rgba = vec![200u8; usize::try_from(w * h * 4).unwrap()];
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out).write_image(&rgba, w, h, image::ExtendedColorType::Rgba8).unwrap();
    out
}

#[test]
fn a_picture_within_the_sides_is_taken_and_one_past_them_is_not() {
    let side = u32::try_from(crate::MAX_PICTURE_SIDE).unwrap();
    assert!(matches!(picture(&png(40, 30)), Some(Event::PasteImage(i)) if i.size == [40, 30]));
    assert!(matches!(picture(&png(side, 1)), Some(Event::PasteImage(_))));
    assert!(picture(&png(side + 1, 1)).is_none());
    assert!(picture(&png(1, side + 1)).is_none());
    assert!(picture(b"not a picture").is_none());
}
