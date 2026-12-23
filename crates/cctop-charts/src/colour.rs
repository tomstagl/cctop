//! Colour arithmetic: OKLab, WCAG contrast, and what Claude Code makes of a
//! Raster's colour before it reaches the terminal. Shared by the palettes
//! here and by the TUI's series ramp (`src/series.rs`).

use crate::spec::Rgb;

fn srgb_to_linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(c: f64) -> f64 {
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn unit(rgb: Rgb) -> [f64; 3] {
    [
        rgb.0 as f64 / 255.0,
        rgb.1 as f64 / 255.0,
        rgb.2 as f64 / 255.0,
    ]
}

/// Quantise the way the generator does (`Math.round` after clamping), so
/// the pinned hexes agree byte for byte.
fn quantise(v: [f64; 3]) -> Rgb {
    let q = |x: f64| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
    (q(v[0]), q(v[1]), q(v[2]))
}

/// sRGB → OKLab (Björn Ottosson's matrices).
pub fn rgb_to_oklab(rgb: Rgb) -> [f64; 3] {
    let [r, g, b] = unit(rgb).map(srgb_to_linear);
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
    ]
}

/// OKLab → sRGB, clamped to gamut.
pub fn oklab_to_rgb(lab: [f64; 3]) -> Rgb {
    let [big_l, a, b] = lab;
    let l = (big_l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (big_l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (big_l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
    quantise([
        linear_to_srgb(4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s),
        linear_to_srgb(-1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s),
        linear_to_srgb(-0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701 * s),
    ])
}

fn luminance(rgb: Rgb) -> f64 {
    let [r, g, b] = unit(rgb).map(srgb_to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// WCAG contrast ratio, ≥ 1.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// What a Raster shows of a colour in truecolor: Claude Code keeps four bits a
/// channel (measured on 2.1.354, 440 of 440 colours).
pub fn twelve_bit(c: Rgb) -> Rgb {
    let q = |v: u8| ((v as u16 + 8) / 17 * 17) as u8;
    (q(c.0), q(c.1), q(c.2))
}

/// The xterm 256-colour entry a Raster shows on a 256-colour terminal, its
/// index and its colour. Claude Code rounds to 12 bits first, then takes the
/// nearest entry of the cube and the grey ramp; of two as near, the later.
pub fn xterm256(c: Rgb) -> (u8, Rgb) {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let c = twelve_bit(c);
    let distance = |p: Rgb| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(c.0, p.0) + d(c.1, p.1) + d(c.2, p.2)
    };
    let entry = |i: u8| {
        if i >= 232 {
            let v = 8 + 10 * (i - 232);
            return (v, v, v);
        }
        let n = (i - 16) as usize;
        (LEVELS[n / 36], LEVELS[n / 6 % 6], LEVELS[n % 6])
    };
    let mut best = (i32::MAX, 16, (0, 0, 0));
    for i in 16..=255u8 {
        let p = entry(i);
        if distance(p) <= best.0 {
            best = (distance(p), i, p);
        }
    }
    (best.1, best.2)
}

/// The xterm 256-colour entry Claude Code shows for the colour of a text on a
/// 256-colour terminal, its index and its colour. Not a Raster's rounding
/// ([`xterm256`]): a grey takes the grey ramp, any other colour the nearest
/// level of the cube a channel, so an almost grey one can come out far off.
pub fn text256(c: Rgb) -> (u8, Rgb) {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if c.0 == c.1 && c.1 == c.2 {
        return match c.0 {
            0..=7 => (16, (0, 0, 0)),
            249..=255 => (231, (255, 255, 255)),
            v => {
                let step = ((v - 8) as f64 / 247.0 * 24.0).round() as u8;
                let v = 8 + 10 * step;
                (232 + step, (v, v, v))
            }
        };
    }
    let level = |v: u8| (v as f64 / 255.0 * 5.0).round() as u8;
    let (r, g, b) = (level(c.0), level(c.1), level(c.2));
    let shown = |l: u8| LEVELS[l as usize];
    (16 + 36 * r + 6 * g + b, (shown(r), shown(g), shown(b)))
}

/// `n` steps from `from` to `to`, evenly apart in OKLab, each as a Raster
/// shows it ([`twelve_bit`]).
pub fn ramp(from: Rgb, to: Rgb, n: usize) -> Vec<Rgb> {
    let (a, b) = (rgb_to_oklab(from), rgb_to_oklab(to));
    (0..n)
        .map(|i| {
            let t = i as f64 / n.saturating_sub(1).max(1) as f64;
            let at = |k: usize| a[k] + (b[k] - a[k]) * t;
            twelve_bit(oklab_to_rgb([at(0), at(1), at(2)]))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pairs read off a 256-colour terminal under Claude Code 2.1.354.
    #[test]
    fn xterm256_is_what_claude_code_shows() {
        for (v, want) in [
            ((95, 95, 95), 241),
            ((175, 175, 175), 248),
            ((8, 8, 8), 16),
            ((28, 28, 28), 235),
            ((128, 128, 128), 102),
            ((148, 148, 148), 247),
            ((228, 228, 228), 253),
            ((0, 0, 95), 17),
        ] {
            assert_eq!(xterm256(v).0, want, "{v:?}");
        }
        assert_eq!(xterm256((0, 0, 95)).1, (0, 0, 95));
    }

    /// The colours of the Coach page's band and its large number, read off a
    /// 256-colour terminal under Claude Code.
    #[test]
    fn text256_is_what_claude_code_shows() {
        for (v, want) in [
            ((0xEE, 0x44, 0x44), 203),
            ((0xDD, 0xAA, 0x44), 179),
            ((0x88, 0x88, 0x99), 145),
            ((0xCC, 0x11, 0x11), 160),
            ((0x77, 0x44, 0x00), 94),
            ((0x55, 0x55, 0x66), 102),
            ((0x00, 0x44, 0x77), 24),
            ((0x22, 0x22, 0x22), 235),
        ] {
            assert_eq!(text256(v).0, want, "{v:?}");
        }
        assert_eq!(text256((0x55, 0x55, 0x66)).1, (135, 135, 135));
        assert_eq!(text256((0x55, 0x55, 0x55)), (239, (78, 78, 78)));
    }

    #[test]
    fn twelve_bit_rounds_as_a_raster() {
        assert_eq!(twelve_bit((0x5F, 0x87, 0xAF)), (0x66, 0x88, 0xAA));
        assert_eq!(twelve_bit((145, 71, 19)), (153, 68, 17));
        for n in 0..16u8 {
            let v = n * 17;
            assert_eq!(twelve_bit((v, v, v)), (v, v, v));
        }
    }
}
