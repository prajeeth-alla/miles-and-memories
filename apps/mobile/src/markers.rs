//! What a place looks like: the UI's icon and color of its kind, and the same
//! as a picture for the map.

use mm_domain::{Coordinate, PlaceKind};
use mm_map_core::{HEADING_IMAGE, Marker, MarkerImage};
use slint::{ComponentHandle, Model};

use crate::{App, Digits, Kinds};

/// Pixels of a picture, for the sharpest screens there are.
const SIZE: u32 = 136;
const SCALE: f32 = 4.0;

pub(crate) fn kind_index(kind: PlaceKind) -> i32 {
    PlaceKind::ALL.iter().position(|known| *known == kind).map_or(0, |index| index as i32)
}

pub(crate) fn kind_at(index: i32) -> PlaceKind {
    usize::try_from(index).ok().and_then(|index| PlaceKind::ALL.get(index)).copied().unwrap_or_default()
}

/// Of a saved place, or the one on the card: the color is all around.
pub(crate) fn marker(kind: PlaceKind, at: Coordinate) -> Marker {
    Marker { at, image: kind.key().into() }
}

/// Of a place that was found: white, with the color in the icon.
pub(crate) fn found_marker(kind: PlaceKind, at: Coordinate) -> Marker {
    Marker { at, image: format!("{}-found", kind.key()) }
}

/// How many stops of a day get a number. Two digits fit a marker.
pub(crate) const MOST_STOPS: usize = 99;

/// The name of the picture of a day's stop.
pub(crate) fn stop_image(number: usize, done: bool) -> String {
    format!("stop-{number}{}", if done { "-done" } else { "" })
}

/// The numbers of so many stops: red, and grey for what is done.
pub(crate) fn stop_images(ui: &App, stops: usize) -> Vec<MarkerImage> {
    const RED: [u8; 3] = [0xd8, 0x1f, 0x26];
    const GREY: [u8; 3] = [0x6b, 0x70, 0x78];
    let digits: Vec<_> = ui.global::<Digits>().get_all().iter().map(|digit| digit.to_rgba8()).collect();
    let mut images = Vec::new();
    for number in 1..=stops.min(MOST_STOPS) {
        let parts: Vec<_> =
            number.to_string().bytes().filter_map(|digit| digits.get(usize::from(digit - b'0'))?.as_ref()).collect();
        let width: u32 = parts.iter().map(|part| part.width()).sum();
        let glyph = |x: u32, y: u32| -> f32 {
            let Some(mut x) = x.checked_sub((SIZE - width.min(SIZE)) / 2) else { return 0.0 };
            for part in &parts {
                if x < part.width() {
                    let y = y.checked_sub((SIZE - part.height().min(SIZE)) / 2).filter(|y| *y < part.height());
                    let pixel = y.and_then(|y| part.as_slice().get((y * part.width() + x) as usize));
                    return pixel.map_or(0.0, |pixel| f32::from(pixel.a) / 255.0);
                }
                x -= part.width();
            }
            0.0
        };
        for (done, color) in [(false, RED), (true, GREY)] {
            let pixels = disc(color, [255; 3], color, &glyph);
            images.push(MarkerImage {
                name: stop_image(number, done),
                width: SIZE,
                height: SIZE,
                pixels,
                scale: SCALE,
            });
        }
    }
    images
}

pub(crate) fn images(ui: &App) -> Vec<MarkerImage> {
    let looks = ui.global::<Kinds>().get_all();
    let mut images = Vec::new();
    if let Some(arrow) = ui.global::<Digits>().get_heading().to_rgba8_premultiplied() {
        let (width, height) = (arrow.width(), arrow.height());
        let pixels = arrow.as_bytes().to_vec();
        images.push(MarkerImage { name: HEADING_IMAGE.into(), width, height, pixels, scale: SCALE });
    }
    for (kind, look) in PlaceKind::ALL.into_iter().zip(looks.iter()) {
        let color = look.color.to_argb_u8();
        let color = [color.red, color.green, color.blue];
        let icon = look.icon.to_rgba8();
        if icon.is_none() {
            tracing::warn!(kind = kind.key(), "its icon has no pixels");
        }
        let glyph = |x: u32, y: u32| -> f32 {
            let Some(icon) = &icon else { return 0.0 };
            // In the middle of the picture, as it is.
            let (left, top) = ((SIZE - icon.width().min(SIZE)) / 2, (SIZE - icon.height().min(SIZE)) / 2);
            match (x.checked_sub(left), y.checked_sub(top)) {
                (Some(x), Some(y)) if x < icon.width() && y < icon.height() => {
                    icon.as_slice().get((y * icon.width() + x) as usize).map_or(0.0, |pixel| f32::from(pixel.a) / 255.0)
                }
                _ => 0.0,
            }
        };
        const WHITE: [u8; 3] = [255; 3];
        let mut add = |name: String, fill, ink| {
            let pixels = disc(fill, ink, color, &glyph);
            images.push(MarkerImage { name, width: SIZE, height: SIZE, pixels, scale: SCALE });
        };
        add(kind.key().into(), color, WHITE);
        add(format!("{}-found", kind.key()), WHITE, color);
    }
    images
}

/// A disc with a glyph, a ring in white or the color, and soft edges.
/// Premultiplied RGBA.
fn disc(fill: [u8; 3], ink: [u8; 3], color: [u8; 3], glyph: &impl Fn(u32, u32) -> f32) -> Vec<u8> {
    let middle = SIZE as f32 / 2.0;
    let (outer, inner) = (middle - 2.0, middle - 11.0);
    let ring = if fill == color { [255; 3] } else { color };
    let inner = if fill == color { inner } else { outer - 5.0 };
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle);
            let alpha = (outer - distance + 0.5).clamp(0.0, 1.0);
            let filled = (inner - distance + 0.5).clamp(0.0, 1.0);
            let drawn = glyph(x, y) * filled;
            for channel in 0..3 {
                let mix = |a: f32, b: f32, part: f32| a + (b - a) * part;
                let base = mix(ring[channel].into(), fill[channel].into(), filled);
                pixels.push((mix(base, ink[channel].into(), drawn) * alpha).round() as u8);
            }
            pixels.push((alpha * 255.0).round() as u8);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disc_has_a_ring_a_fill_and_its_glyph() {
        let (red, white) = ([200, 0, 0], [255; 3]);
        let pixels = disc(red, white, red, &|x, _| if x < SIZE / 2 { 1.0 } else { 0.0 });
        let at = |x: u32, y: u32| &pixels[((y * SIZE + x) * 4) as usize..][..4];
        assert_eq!(at(0, 0), [0, 0, 0, 0]);
        assert_eq!(at(SIZE / 2, 5), [255, 255, 255, 255]);
        assert_eq!(at(SIZE / 2 - 10, SIZE / 2), [255, 255, 255, 255]);
        assert_eq!(at(SIZE / 2 + 10, SIZE / 2), [200, 0, 0, 255]);
    }

    #[test]
    fn kinds_have_an_index() {
        for (index, kind) in PlaceKind::ALL.into_iter().enumerate() {
            assert_eq!((kind_index(kind), kind_at(index as i32)), (index as i32, kind));
        }
        assert_eq!(kind_at(-1), PlaceKind::Other);
    }
}
