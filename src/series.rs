//! The sequential series ramp: composition colours derived from a theme's
//! own `accent`, so `ok` / `warn` / `crit` keep meaning threshold state and
//! nothing else (PRD dashboard-v2 §5). Lightness carries the order — how
//! much the person can do about a slice — and the near end is solved
//! against the theme's background until it clears the contrast floor, so a
//! user-authored theme gets a correct ramp for free. A port of
//! `tasks/design-dashboard-v2/series-ramp.mjs`, which generates the table
//! PRD §5.2 quotes; the tests pin the six bundled themes to it.

pub use cctop_charts::colour::{contrast, oklab_to_rgb, rgb_to_oklab};
/// sRGB, 0–255 per channel.
pub use cctop_charts::Rgb;

/// WCAG contrast the near endpoint must clear against the background.
pub const FLOOR: f64 = 3.2;

/// OKLCH: lightness, chroma, hue (radians).
fn lch(rgb: Rgb) -> (f64, f64, f64) {
    let [l, a, b] = rgb_to_oklab(rgb);
    (l, a.hypot(b), b.atan2(a))
}

fn from_lch(l: f64, c: f64, h: f64) -> Rgb {
    oklab_to_rgb([l, c * h.cos(), c * h.sin()])
}

/// OKLab lightness, 0–1.
pub fn lightness(rgb: Rgb) -> f64 {
    rgb_to_oklab(rgb)[0]
}

/// OKLab distance × 100 (the ΔE the generator reports).
pub fn delta_e(a: Rgb, b: Rgb) -> f64 {
    let (p, q) = (rgb_to_oklab(a), rgb_to_oklab(b));
    100.0 * ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}

/// `n` steps from `accent`'s hue, dim to bright on a dark background and
/// bright to dim on a light one: step 0 is what the person cannot change,
/// step `n − 1` what they can. The near end sits where it just clears
/// [`FLOOR`] against `bg`.
pub fn ramp(bg: Rgb, accent: Rgb, n: usize) -> Vec<Rgb> {
    let (a_l, a_c, a_h) = lch(accent);
    let bg_l = lch(bg).0;
    let dark = bg_l < 0.5;
    let c_near = a_c * 0.28;
    let (mut lo, mut hi) = if dark { (bg_l, 0.98) } else { (0.0, bg_l) };
    for _ in 0..40 {
        let m = (lo + hi) / 2.0;
        let ok = contrast(from_lch(m, c_near, a_h), bg) >= FLOOR;
        match (dark, ok) {
            (true, true) | (false, false) => hi = m,
            (true, false) | (false, true) => lo = m,
        }
    }
    let near = if dark { hi } else { lo };
    let span = if n <= 3 { 0.30 } else { 0.26 };
    let far = if dark {
        (near + span).max(a_l + 0.14).min(0.94)
    } else {
        (near - span).min(a_l - 0.10).max(0.30)
    };
    (0..n)
        .map(|i| {
            let p = if n > 1 {
                i as f64 / (n - 1) as f64
            } else {
                0.0
            };
            from_lch(near + (far - near) * p, a_c * (0.28 + 0.72 * p), a_h)
        })
        .collect()
}

/// `#RRGGBB`, upper case, as the generator prints.
pub fn hex(rgb: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb.0, rgb.1, rgb.2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(h: &str) -> Rgb {
        let v = u32::from_str_radix(&h[1..], 16).unwrap();
        ((v >> 16) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8)
    }

    /// The six bundled themes, pinned to `series-ramp.mjs`'s output — the
    /// table in PRD dashboard-v2 §5.2 and every artboard. A property test
    /// alone would let the port drift from all of them.
    #[test]
    fn bundled_themes_match_the_generator() {
        let table = [
            ("#0E1318", "#4CC2C2", ["#516A69", "#69AAAA", "#7EF0F0"]),
            ("#F1F3F6", "#177F86", ["#768B8D", "#316569", "#003F46"]),
            ("#2E3440", "#88C0D0", ["#768488", "#95B7C1", "#B4EEFE"]),
            ("#282828", "#83A598", ["#6F7774", "#92A89F", "#B7DBCD"]),
            ("#1E1E2E", "#89DCEB", ["#5E7275", "#83B4BD", "#A7FBFF"]),
            ("#000000", "#C2A0FF", ["#615A71", "#A591CC", "#EFCDFF"]),
        ];
        for (bg, accent, want) in table {
            let got: Vec<String> = ramp(parse(bg), parse(accent), 3)
                .iter()
                .map(|c| hex(*c))
                .collect();
            assert_eq!(got, want, "{bg} / {accent}");
        }
        // Five steps, default-dark, as the generator prints for panel 1.
        let five: Vec<String> = ramp(parse("#0E1318"), parse("#4CC2C2"), 5)
            .iter()
            .map(|c| hex(*c))
            .collect();
        assert_eq!(
            five,
            ["#516A69", "#5D8989", "#69AAAA", "#74CDCC", "#7EF0F0"]
        );
    }

    /// Monotone lightness in the background's direction and the contrast
    /// floor at every step, for the six bundled themes and two synthetic
    /// extremes (achromatic, both polarities).
    #[test]
    fn monotone_and_above_the_floor() {
        let cases = [
            ("#0E1318", "#4CC2C2"),
            ("#F1F3F6", "#177F86"),
            ("#2E3440", "#88C0D0"),
            ("#282828", "#83A598"),
            ("#1E1E2E", "#89DCEB"),
            ("#000000", "#C2A0FF"),
            ("#000000", "#FFFFFF"),
            ("#FFFFFF", "#000000"),
        ];
        for (bg, accent) in cases {
            let (bg, accent) = (parse(bg), parse(accent));
            let dark = lightness(bg) < 0.5;
            for n in [3, 5] {
                let steps = ramp(bg, accent, n);
                assert_eq!(steps.len(), n);
                for w in steps.windows(2) {
                    let (a, b) = (lightness(w[0]), lightness(w[1]));
                    assert!(if dark { b > a } else { b < a }, "{bg:?} n={n} {a} → {b}");
                }
                for s in &steps {
                    assert!(
                        contrast(*s, bg) >= FLOOR - 0.01,
                        "{bg:?} {} {:.2}",
                        hex(*s),
                        contrast(*s, bg)
                    );
                }
            }
        }
    }

    /// Three steps clear the categorical floor (ΔE ≥ 15) on five bundled
    /// themes; `default-light`'s tighter pair lands at 13.7, where the
    /// alternating glyph makes it legal (PRD §5.2). Five never do — which
    /// is why panel 1 names every slice.
    #[test]
    fn adjacent_distances_as_the_prd_says() {
        let three = ramp(parse("#F1F3F6"), parse("#177F86"), 3);
        assert!((delta_e(three[1], three[2]) - 13.7).abs() < 0.1);
        let dark = ramp(parse("#0E1318"), parse("#4CC2C2"), 3);
        assert!(delta_e(dark[0], dark[1]) > 15.0 && delta_e(dark[1], dark[2]) > 15.0);
        let five = ramp(parse("#0E1318"), parse("#4CC2C2"), 5);
        assert!(five.windows(2).all(|w| delta_e(w[0], w[1]) < 15.0));
        assert_eq!(ramp(parse("#000000"), parse("#4CC2C2"), 1).len(), 1);
    }
}
