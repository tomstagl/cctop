//! Colours by role: the palette charts, legends, the TUI and the pane share,
//! in a dark and a light variant.

use serde::{Deserialize, Serialize};

use crate::spec::{Rgb, Role};

/// Which variant a chart is drawn in: what the surface sits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Palette {
    #[default]
    Dark,
    Light,
}

/// The steps of a ramp from few to many.
pub const STEPS: usize = 8;

/// What a renderer resolves a spec's roles against. Every colour that is
/// drawn is a 12-bit colour ([`crate::colour::twelve_bit`]), so Claude Code
/// shows it unchanged in truecolor and `cctop run` can reduce it to the same
/// 256-colour entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    /// What the chart sits on, for the contrast tests: never painted (cells
    /// leave the terminal's default, pictures are transparent).
    pub bg: Rgb,
    /// Tracks, the baseline, the midline: the parts of a chart with no data.
    pub track: Rgb,
    /// What is there without being the news: Claude's own part of a bar beside
    /// its helpers' (#90).
    pub plain: Rgb,
    pub fg: Rgb,
    pub dim: Rgb,
    pub accent: Rgb,
    pub ok: Rgb,
    pub warn: Rgb,
    pub crit: Rgb,
    pub s0: Rgb,
    pub s1: Rgb,
    pub s2: Rgb,
    /// Few to many, away from the background: every ramp but `s1`'s and `warm`'s.
    pub accent_ramp: [Rgb; STEPS],
    pub s1_ramp: [Rgb; STEPS],
    /// Sand to red, few to many: the Overview page's own.
    pub warm_ramp: [Rgb; STEPS],
    /// Sand to orange, few to many: the same chart while nothing is wrong,
    /// two of its values to a step.
    pub calm_ramp: [Rgb; STEPS / 2],
}

impl Theme {
    /// On a dark background (`default-dark`'s).
    pub const DARK: Theme = Theme {
        bg: (0x0E, 0x13, 0x18),
        track: (0x33, 0x33, 0x33),
        plain: (0x66, 0x66, 0x66),
        fg: (0xEE, 0xEE, 0xEE),
        dim: (0x88, 0x88, 0x99),
        accent: (0x44, 0xCC, 0xCC),
        ok: (0x77, 0xCC, 0x77),
        warn: (0xDD, 0xAA, 0x44),
        crit: (0xEE, 0x44, 0x44),
        s0: (0x77, 0xAA, 0xCC),
        s1: (0xAA, 0x77, 0xEE),
        s2: (0x44, 0xCC, 0xCC),
        accent_ramp: [
            (0x00, 0x77, 0x88),
            (0x33, 0x88, 0x99),
            (0x44, 0x99, 0xAA),
            (0x66, 0xAA, 0xBB),
            (0x77, 0xBB, 0xCC),
            (0x88, 0xCC, 0xDD),
            (0xAA, 0xDD, 0xEE),
            (0xBB, 0xEE, 0xFF),
        ],
        s1_ramp: [
            (0x88, 0x44, 0xBB),
            (0x99, 0x55, 0xCC),
            (0xAA, 0x66, 0xCC),
            (0xBB, 0x77, 0xDD),
            (0xCC, 0x99, 0xDD),
            (0xDD, 0xAA, 0xEE),
            (0xEE, 0xBB, 0xEE),
            (0xFF, 0xCC, 0xFF),
        ],
        warm_ramp: [
            (0xEE, 0xDD, 0xAA),
            (0xEE, 0xCC, 0x99),
            (0xEE, 0xAA, 0x88),
            (0xEE, 0x99, 0x77),
            (0xEE, 0x88, 0x66),
            (0xEE, 0x66, 0x44),
            (0xDD, 0x44, 0x33),
            (0xDD, 0x22, 0x22),
        ],
        calm_ramp: [
            (0xEE, 0xDD, 0xAA),
            (0xEE, 0xCC, 0x88),
            (0xEE, 0xBB, 0x66),
            (0xDD, 0x99, 0x33),
        ],
    };

    /// On a light background (`default-light`'s).
    pub const LIGHT: Theme = Theme {
        bg: (0xF1, 0xF3, 0xF6),
        track: (0xCC, 0xCC, 0xDD),
        plain: (0x88, 0x88, 0x88),
        fg: (0x22, 0x22, 0x22),
        // A true grey: Claude Code shows a bluish one as a text's colour far
        // lighter at 256 colours (`colour::text256`).
        dim: (0x55, 0x55, 0x55),
        accent: (0x00, 0x44, 0x77),
        ok: (0x00, 0x77, 0x00),
        warn: (0x77, 0x44, 0x00),
        crit: (0xCC, 0x11, 0x11),
        s0: (0x44, 0x77, 0xAA),
        s1: (0x77, 0x44, 0xAA),
        s2: (0x00, 0x44, 0x77),
        accent_ramp: [
            (0x33, 0x88, 0xAA),
            (0x33, 0x77, 0x99),
            (0x33, 0x66, 0x88),
            (0x22, 0x55, 0x77),
            (0x22, 0x44, 0x66),
            (0x22, 0x33, 0x55),
            (0x11, 0x22, 0x44),
            (0x11, 0x11, 0x33),
        ],
        s1_ramp: [
            (0xAA, 0x66, 0xDD),
            (0x99, 0x55, 0xCC),
            (0x77, 0x44, 0xBB),
            (0x66, 0x44, 0xAA),
            (0x44, 0x33, 0x99),
            (0x33, 0x22, 0x88),
            (0x22, 0x11, 0x77),
            (0x11, 0x00, 0x66),
        ],
        // Sand to red on a light background: no eight steps are 3:1 and apart
        // at 256 colours, so two values share one. The height says the rest.
        warm_ramp: [
            (0xAA, 0x77, 0x22),
            (0xAA, 0x77, 0x22),
            (0xBB, 0x66, 0x00),
            (0xBB, 0x66, 0x00),
            (0xAA, 0x22, 0x11),
            (0xAA, 0x22, 0x11),
            (0x88, 0x11, 0x11),
            (0x88, 0x11, 0x11),
        ],
        calm_ramp: [
            (0xAA, 0x77, 0x22),
            (0xAA, 0x77, 0x22),
            (0xBB, 0x66, 0x00),
            (0xBB, 0x66, 0x00),
        ],
    };

    pub fn of(palette: Palette) -> &'static Theme {
        match palette {
            Palette::Dark => &Theme::DARK,
            Palette::Light => &Theme::LIGHT,
        }
    }

    pub fn role(&self, role: Role) -> Rgb {
        match role {
            Role::Fg => self.fg,
            Role::Dim => self.dim,
            Role::Accent => self.accent,
            Role::Ok => self.ok,
            Role::Warn => self.warn,
            Role::Crit => self.crit,
            Role::S0 => self.s0,
            Role::S1 => self.s1,
            Role::S2 => self.s2,
            Role::Warm => self.warm_ramp[1],
        }
    }

    /// The colour of `step`, 1 to [`STEPS`] from few to many, drawn with
    /// `role`; a calm chart's `warm` ends before red.
    pub(crate) fn step(&self, role: Role, step: usize, calm: bool) -> Rgb {
        let i = step.clamp(1, STEPS) - 1;
        match role {
            Role::S1 => self.s1_ramp[i],
            Role::Warm if calm => self.calm_ramp[i / 2],
            Role::Warm => self.warm_ramp[i],
            _ => self.accent_ramp[i],
        }
    }

    /// What is expected, not measured: the forecast.
    pub(crate) fn quiet(&self) -> Rgb {
        self.accent_ramp[0]
    }
}

/// `a` → `b` by `t` in 0..=1, per channel in sRGB.
pub(crate) fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let ch = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    (ch(a.0, b.0), ch(a.1, b.1), ch(a.2, b.2))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::{contrast, ramp, rgb_to_oklab, twelve_bit, xterm256};

    const BOTH: [(&str, Theme); 2] = [("dark", Theme::DARK), ("light", Theme::LIGHT)];

    /// The colours a mark of its own is drawn with, beside the ramps.
    fn marks(t: &Theme) -> [(&'static str, Rgb); 7] {
        [
            ("accent", t.accent),
            ("ok", t.ok),
            ("warn", t.warn),
            ("crit", t.crit),
            ("s0", t.s0),
            ("s1", t.s1),
            ("s2", t.s2),
        ]
    }

    fn ramps(t: &Theme) -> [(&'static str, Vec<Rgb>); 2] {
        [
            ("accent ramp", t.accent_ramp.to_vec()),
            ("s1 ramp", t.s1_ramp.to_vec()),
        ]
    }

    #[test]
    fn the_palette_is_twelve_bit() {
        for (name, t) in BOTH {
            let colours = marks(&t)
                .into_iter()
                .chain([
                    ("track", t.track),
                    ("plain", t.plain),
                    ("fg", t.fg),
                    ("dim", t.dim),
                ])
                .map(|c| c.1)
                .chain(ramps(&t).into_iter().flat_map(|r| r.1));
            for c in colours {
                assert_eq!(twelve_bit(c), c, "{name}");
            }
        }
    }

    #[test]
    fn ramps_are_oklab_steps() {
        for (name, t) in BOTH {
            for (which, r) in ramps(&t) {
                assert_eq!(ramp(r[0], r[STEPS - 1], STEPS), r, "{name} {which}");
            }
        }
    }

    /// Each step is another entry of the 256 colours, and lighter (or
    /// darker) than the one before, also after that reduction. The last ramp
    /// is the red to sand #79 asks for: it works at 256 too.
    #[test]
    fn neighbouring_ramp_steps_stay_distinct_at_256() {
        let mut all: Vec<(String, Vec<Rgb>)> = Vec::new();
        for (name, t) in BOTH {
            all.extend(
                ramps(&t)
                    .into_iter()
                    .map(|(w, r)| (format!("{name} {w}"), r)),
            );
        }
        all.push((
            "red to sand".into(),
            ramp((0xBB, 0x33, 0x00), (0xFF, 0xEE, 0x88), STEPS),
        ));
        for (name, r) in all {
            let shown: Vec<(u8, Rgb)> = r.iter().map(|c| xterm256(*c)).collect();
            let distinct: std::collections::BTreeSet<u8> = shown.iter().map(|s| s.0).collect();
            assert_eq!(distinct.len(), STEPS, "{name}: {shown:?}");
            let light: Vec<f64> = shown.iter().map(|s| rgb_to_oklab(s.1)[0]).collect();
            let up = light[STEPS - 1] > light[0];
            for w in light.windows(2) {
                assert!((w[1] > w[0]) == up, "{name}: {light:?}");
            }
        }
    }

    #[test]
    fn marks_reach_3_and_text_4_5() {
        for (name, t) in BOTH {
            let check = |what: &str, c: Rgb, least: f64| {
                for (depth, c) in [("rgb", c), ("256", xterm256(c).1)] {
                    let got = contrast(c, t.bg);
                    assert!(got >= least, "{name} {what} at {depth}: {got:.2}");
                }
            };
            for (what, c) in marks(&t) {
                check(what, c, 3.0);
            }
            check("plain", t.plain, 3.0);
            for (what, r) in ramps(&t) {
                r.iter().for_each(|c| check(what, *c, 3.0));
            }
            // The roles printed as text beside the charts.
            for (what, c) in [
                ("fg", t.fg),
                ("dim", t.dim),
                ("accent", t.accent),
                ("warn", t.warn),
            ] {
                check(what, c, 4.5);
            }
        }
    }

    /// The page's ramp: on dark eight steps apart, each darker than the one
    /// before; on light at least four, none lighter.
    #[test]
    fn the_warm_ramp_reads_on_both_backgrounds() {
        assert_eq!(
            ramp((0xEE, 0xDD, 0xAA), (0xDD, 0x22, 0x22), STEPS),
            Theme::DARK.warm_ramp
        );
        for (name, t, least) in [("dark", Theme::DARK, 8), ("light", Theme::LIGHT, 4)] {
            let shown: Vec<(u8, Rgb)> = t.warm_ramp.iter().map(|c| xterm256(*c)).collect();
            for (c, s) in t.warm_ramp.iter().zip(&shown) {
                assert_eq!(twelve_bit(*c), *c, "{name}");
                for c in [*c, s.1] {
                    let got = contrast(c, t.bg);
                    assert!(got >= 3.0, "{name} {c:?}: {got:.3}");
                }
            }
            let distinct: std::collections::BTreeSet<u8> = shown.iter().map(|s| s.0).collect();
            assert!(distinct.len() >= least, "{name}: {shown:?}");
            for w in t
                .warm_ramp
                .windows(2)
                .chain(shown.iter().map(|s| s.1).collect::<Vec<_>>().windows(2))
            {
                let (a, b) = (rgb_to_oklab(w[0])[0], rgb_to_oklab(w[1])[0]);
                assert!(b < a || (b == a && least < 8), "{name}: {w:?}");
            }
        }
    }

    /// At 256 colours too the dearest turn is a red one, not an orange.
    #[test]
    fn the_warm_ramp_ends_in_red() {
        let hue = |c: Rgb| {
            let [_, a, b] = rgb_to_oklab(c);
            b.atan2(a).to_degrees()
        };
        for (name, t) in [("dark", Theme::DARK), ("light", Theme::LIGHT)] {
            let shown: Vec<f64> = t
                .warm_ramp
                .iter()
                .map(|c| hue(xterm256(*c).1) as f64)
                .collect();
            // The steps between wobble with the palette's cubes; the end must not.
            // Red lies below 35 degrees, orange above.
            assert!(shown[STEPS - 1] < 35.0, "{name}: {shown:.0?}");
        }
    }

    /// The calm steps read on their background and are no red, also at 256
    /// colours; on dark each is a colour of its own.
    #[test]
    fn the_calm_ramp_reads_and_ends_before_red() {
        for (name, t, least) in [("dark", Theme::DARK, 4), ("light", Theme::LIGHT, 2)] {
            let mut entries = std::collections::BTreeSet::new();
            for c in t.calm_ramp {
                assert_eq!(twelve_bit(c), c, "{name}");
                let (entry, shown) = xterm256(c);
                entries.insert(entry);
                for c in [c, shown] {
                    let [_, a, b] = rgb_to_oklab(c);
                    let hue = b.atan2(a).to_degrees();
                    assert!(hue > 45.0, "{name} {c:?}: {hue:.0}");
                    assert!(contrast(c, t.bg) >= 3.0, "{name} {c:?}");
                }
            }
            assert_eq!(entries.len(), least, "{name}");
        }
    }

    /// Claude Code reduces a text colour by another formula than a Raster's:
    /// the nearest sixth of each channel, not rounded to 12 bits first. A
    /// legend's swatch is text, its mark is not; both must show one colour.
    #[test]
    fn a_swatch_and_its_mark_share_a_256_entry() {
        const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let text256 = |c: Rgb| {
            let l = |v: u8| LEVELS[(v as f64 / 51.0).round() as usize];
            (l(c.0), l(c.1), l(c.2))
        };
        for (name, t) in BOTH {
            for (what, c) in marks(&t) {
                assert_eq!(text256(c), xterm256(c).1, "{name} {what}");
            }
        }
    }

    #[test]
    fn mixing() {
        assert_eq!(mix((0, 0, 0), (200, 100, 50), 0.5), (100, 50, 25));
        assert_eq!(mix((10, 10, 10), (20, 20, 20), 0.0), (10, 10, 10));
        assert_eq!(mix((10, 10, 10), (20, 20, 20), 1.0), (20, 20, 20));
    }
}
