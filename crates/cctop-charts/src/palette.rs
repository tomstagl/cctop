//! The colours of a picture, for a PNG that stores one byte a pixel.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// The most colours a PNG palette holds.
pub const PALETTE_MAX: usize = 256;

/// A picture as its colours (straight RGBA as a little-endian word, in the
/// order they first appear) and each pixel's place among them.
pub(crate) struct Indexed {
    pub colours: Vec<u32>,
    pub pixels: Vec<u32>,
}

/// One multiplication a colour: a picture looks up tens of thousands, in
/// the plugin's slow wasm, and nobody picks colours to make them collide.
#[derive(Default)]
struct ColourHasher(u64);

impl Hasher for ColourHasher {
    fn write(&mut self, _: &[u8]) {
        unreachable!("only u32 colours are hashed")
    }
    fn write_u32(&mut self, c: u32) {
        let h = (c as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = h ^ (h >> 32);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

impl Indexed {
    pub fn new(rgba: &[u8]) -> Indexed {
        let mut colours = Vec::new();
        let mut places: HashMap<u32, u32, BuildHasherDefault<ColourHasher>> = HashMap::default();
        let mut pixels = Vec::with_capacity(rgba.len() / 4);
        // Most pixels have the colour of the one before: no lookup for those.
        let mut last = None;
        for p in rgba.chunks_exact(4) {
            let c = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
            let i = match last {
                Some((l, i)) if l == c => i,
                _ => *places.entry(c).or_insert_with(|| {
                    colours.push(c);
                    colours.len() as u32 - 1
                }),
            };
            last = Some((c, i));
            pixels.push(i);
        }
        Indexed { colours, pixels }
    }

    pub fn fits_palette(&self) -> bool {
        self.colours.len() <= PALETTE_MAX
    }

    /// Brings the picture down to at most [`PALETTE_MAX`] colours. The
    /// colours with the most pixels stay exact, and a rarer one becomes one
    /// of them that is at most `t` away in every premultiplied channel, with
    /// the smallest `t` that is enough.
    pub fn limit(&mut self) {
        if self.fits_palette() {
            return;
        }
        let n = self.colours.len();
        let mut count = vec![0u32; n];
        for &i in &self.pixels {
            count[i as usize] += 1;
        }
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(count[i]));
        let shown: Vec<[i32; 4]> = self.colours.iter().map(|&c| premultiplied(c)).collect();
        let far = |a: usize, b: usize| {
            let d = |k: usize| (shown[a][k] - shown[b][k]).abs();
            d(0).max(d(1)).max(d(2)).max(d(3))
        };
        // At 255 every colour is near the first, so one `t` always fits.
        for t in 1..=255 {
            let mut kept: Vec<usize> = Vec::with_capacity(PALETTE_MAX);
            let mut becomes = vec![0u32; n];
            let fits = order.iter().all(|&i| {
                let near = (0..kept.len()).min_by_key(|&k| far(i, kept[k]));
                match near {
                    Some(k) if far(i, kept[k]) <= t => becomes[i] = k as u32,
                    _ if kept.len() == PALETTE_MAX => return false,
                    _ => {
                        becomes[i] = kept.len() as u32;
                        kept.push(i);
                    }
                }
                true
            });
            if fits {
                for p in &mut self.pixels {
                    *p = becomes[*p as usize];
                }
                self.colours = kept.iter().map(|&i| self.colours[i]).collect();
                return;
            }
        }
    }
}

/// What a colour puts on the screen: its channels times its alpha, and the
/// alpha. Two nearly transparent colours are close whatever their hue.
fn premultiplied(c: u32) -> [i32; 4] {
    let [r, g, b, a] = c.to_le_bytes().map(i32::from);
    let m = |v: i32| (v * a + 127) / 255;
    [m(r), m(g), m(b), a]
}
