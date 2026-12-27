//! Golden tests for both renderings of every chart kind, on fixture specs:
//! `poc.json` is the session the approved boards draw (POC 7 pictures,
//! POC 8 cells), `session-b.json` is `cctop query overview` on
//! `fixtures/session-b.jsonl`. Accept new goldens with
//! `INSTA_UPDATE=always cargo test -p cctop-charts`.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use cctop_charts::colour::twelve_bit;
use cctop_charts::{
    encode_png, encode_png_limited, encode_png_small, render_cells, render_rgba, render_svg, Axis,
    Cell, ChartSpec, Forecast, Kind, Marker, Point, Rgb, Role, Series, Theme, Threshold, GLYPHS,
    MAX_PIXELS, PALETTE_MAX, STEPS, SVG_MAX,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize, Clone)]
struct Fixture {
    name: String,
    cols: u16,
    rows: u16,
    spec: ChartSpec,
}

fn load(file: &str) -> Vec<Fixture> {
    let path = format!("{}/tests/fixtures/{file}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn poc() -> Vec<Fixture> {
    load("poc.json")
}

fn every() -> Vec<Fixture> {
    let mut v = poc();
    v.extend(load("session-b.json"));
    v
}

/// The picture size of a chart at `scale` × an 8 × 16 px cell.
fn px(f: &Fixture, scale: u32) -> (u32, u32) {
    (f.cols as u32 * 8 * scale, f.rows as u32 * 16 * scale)
}

const PALETTES: [(&str, Theme); 2] = [("dark", Theme::DARK), ("light", Theme::LIGHT)];

/// The characters alone, one line a row: what a chart says without colour.
fn glyphs(cells: &[Cell], cols: u16) -> String {
    cells
        .chunks(cols as usize)
        .map(|row| row.iter().map(|c| c.ch).collect::<String>())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Cells as text: the glyph rows (`.` for a blank cell), then the `fg` rows
/// and, where a cell has one, the `bg` rows, one letter per colour, and the
/// colours listed below.
fn cells_text(cells: &[Cell], cols: u16) -> String {
    let mut order: Vec<Rgb> = Vec::new();
    let mut letter = |c: Option<Rgb>| -> char {
        let Some(c) = c else { return '.' };
        let i = order.iter().position(|o| *o == c).unwrap_or_else(|| {
            order.push(c);
            order.len() - 1
        });
        (b'a' + i as u8) as char
    };
    let mut rows = |of: &dyn Fn(&Cell) -> Option<Rgb>| -> String {
        cells
            .chunks(cols as usize)
            .map(|r| r.iter().map(|c| letter(of(c))).collect::<String>() + "\n")
            .collect()
    };
    let fg = rows(&|c| c.fg);
    let bg = rows(&|c| c.bg);
    let mut out = format!("{}\n\nfg\n{fg}", glyphs(cells, cols).replace(' ', "."));
    if cells.iter().any(|c| c.bg.is_some()) {
        write!(out, "\nbg\n{bg}").unwrap();
    }
    out.push('\n');
    for (i, c) in order.iter().enumerate() {
        let name = (b'a' + i as u8) as char;
        writeln!(out, "{name} #{:02x}{:02x}{:02x}", c.0, c.1, c.2).unwrap();
    }
    out
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut s, b| {
            write!(s, "{b:02x}").unwrap();
            s
        })
}

#[test]
fn every_kind_has_a_fixture() {
    let kinds: Vec<Kind> = poc().iter().map(|f| f.spec.kind).collect();
    for k in [
        Kind::AreaForecast,
        Kind::CumulativeForecast,
        Kind::Bars,
        Kind::Pills,
        Kind::Heat,
        Kind::StackedBar,
        Kind::Progress,
        Kind::TurnArea,
        Kind::Hill,
    ] {
        assert!(kinds.contains(&k), "{k:?}");
    }
}

#[test]
fn cells_per_kind() {
    for f in poc() {
        let cells = render_cells(&f.spec, f.cols, f.rows, &Theme::DARK);
        insta::assert_snapshot!(format!("cells_{}", f.name), cells_text(&cells, f.cols));
    }
}

fn axis(from: f64, to: f64) -> Axis {
    Axis {
        from,
        to,
        unit: String::new(),
    }
}

fn point(x: f64, y: f64) -> Point {
    Point { x, y, role: None }
}

fn series(role: Role, points: Vec<Point>) -> Series {
    Series {
        name: String::new(),
        role,
        points,
    }
}

fn marker(kind: &str, x: f64, row: Option<usize>, role: Role) -> Marker {
    Marker {
        kind: kind.into(),
        x,
        y: None,
        row,
        role,
    }
}

/// One bar per value, turns from 1, on an axis from 0 to `top`.
fn bars(values: &[f64], top: f64) -> ChartSpec {
    let mut s = ChartSpec::new(Kind::Bars, axis(1.0, values.len() as f64), axis(0.0, top));
    let points = values
        .iter()
        .enumerate()
        .map(|(i, v)| point(i as f64 + 1.0, *v))
        .collect();
    s.series.push(series(Role::Accent, points));
    s
}

fn progress(x: f64, top: f64) -> ChartSpec {
    let mut s = ChartSpec::new(Kind::Progress, axis(0.0, top), axis(0.0, 1.0));
    s.series.push(series(Role::Ok, vec![point(x, 1.0)]));
    s
}

#[test]
fn bars_step_in_eighths_upwards() {
    let spec = bars(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0], 64.0);
    let text = glyphs(&render_cells(&spec, 9, 8, &Theme::DARK), 9);
    insta::assert_snapshot!("eighths_up", text.replace(' ', "."));
    let rows: Vec<&str> = text.lines().collect();
    assert_eq!(rows[7], "▁▂▃▄▅▆▇██");
    assert_eq!(rows[6], "        ▁");
}

#[test]
fn runs_step_in_eighths_sideways() {
    let rows: Vec<String> = (1..=8)
        .map(|x| {
            glyphs(
                &render_cells(&progress(x as f64, 80.0), 10, 1, &Theme::DARK),
                10,
            )
        })
        .collect();
    insta::assert_snapshot!("eighths_sideways", rows.join("\n"));
    let first: String = rows.iter().map(|r| r.chars().next().unwrap()).collect();
    assert_eq!(first, "▏▎▍▌▋▊▉█");
    for r in &rows {
        assert_eq!(r.chars().skip(1).collect::<String>(), "▁".repeat(9));
    }
}

#[test]
fn cells_use_only_portable_glyphs() {
    for (name, theme) in &PALETTES {
        let mut pairs = std::collections::BTreeSet::new();
        for f in every() {
            for rows in [f.rows, 1] {
                let cells = render_cells(&f.spec, f.cols, rows, theme);
                assert_eq!(cells.len(), f.cols as usize * rows as usize, "{}", f.name);
                for c in &cells {
                    assert!(GLYPHS.contains(c.ch), "{name} {}: {c:?}", f.name);
                    if c.ch == ' ' {
                        assert_eq!((c.fg, c.bg), (None, None), "{name} {}", f.name);
                    } else {
                        assert!(c.fg.is_some(), "{name} {}: {c:?}", f.name);
                    }
                    for rgb in [c.fg, c.bg].into_iter().flatten() {
                        assert_eq!(twelve_bit(rgb), rgb, "{name} {}: {c:?}", f.name);
                        assert_ne!(rgb, theme.bg, "{}: the background is never painted", f.name);
                    }
                    pairs.insert((c.fg, c.bg));
                }
                // Charts with open space leave it to the terminal.
                if rows > 1 && !matches!(f.spec.kind, Kind::StackedBar | Kind::Progress) {
                    assert!(cells.iter().any(|c| c.ch == ' '), "{}", f.name);
                }
            }
        }
        // Claude Code holds 1,024 pairs for everything on screen.
        assert!(pairs.len() <= 64, "{name}: {} colour pairs", pairs.len());
    }
}

/// The columns of a chart as strings, top to bottom.
fn columns(spec: &ChartSpec, cols: u16, rows: u16) -> Vec<String> {
    let cells = render_cells(spec, cols, rows, &Theme::DARK);
    (0..cols as usize)
        .map(|x| {
            (0..rows as usize)
                .map(|y| cells[y * cols as usize + x].ch)
                .collect()
        })
        .collect()
}

fn distinct(v: &[String]) -> usize {
    v.iter().collect::<std::collections::BTreeSet<_>>().len()
}

/// #78: no chart relies on colour alone. Only the characters are compared.
#[test]
fn a_mark_is_told_apart_without_colour() {
    // Bars of one height: a turn, a cache rebuild, a helper agent, past 200k.
    for (value, rows) in [(5.0, 8), (4.0, 4), (8.0, 8), (0.1, 8), (8.0, 1)] {
        let mut b = bars(&[value; 4], 8.0);
        b.series[0].points[1].role = Some(Role::Crit);
        b.series[0].points[2].role = Some(Role::S1);
        b.markers.push(marker("over_200k", 4.0, None, Role::Warn));
        let c = columns(&b, 4, rows);
        assert_eq!(distinct(&c), 4, "{value} at {rows}: {c:?}");
    }
    // Pills: reused, rebuilt, no call, thinking dropped.
    let mut p = ChartSpec::new(Kind::Pills, axis(1.0, 4.0), axis(0.0, 1.0));
    p.series.push(series(
        Role::Ok,
        (1..=4).map(|x| point(x as f64, 1.0)).collect(),
    ));
    p.series[0].points[1].role = Some(Role::Crit);
    p.series[0].points[2].role = Some(Role::Dim);
    p.markers
        .push(marker("thinking_dropped", 4.0, None, Role::Warn));
    for rows in [1, 2] {
        let c = columns(&p, 4, rows);
        assert_eq!(distinct(&c), 4, "{rows} rows: {c:?}");
    }
    // The heat map: eight levels and a failure.
    let mut h = ChartSpec::new(Kind::Heat, axis(1.0, 9.0), axis(0.0, 8.0));
    let calls = |x: i32| x.min(8) as f64;
    h.series.push(series(
        Role::Accent,
        (1..=9).map(|x| point(x as f64, calls(x))).collect(),
    ));
    h.markers.push(marker("failed", 9.0, Some(0), Role::Crit));
    let c = columns(&h, 9, 1);
    assert_eq!(distinct(&c), 9, "{c:?}");
}

/// One kind's spec over `values`, turns from 1, on an axis to `top`.
fn per_turn(kind: Kind, values: &[f64], top: f64) -> ChartSpec {
    let mut s = bars(values, top);
    s.kind = kind;
    s.series[0].role = Role::Warm;
    s
}

const PER_TURN: [Kind; 4] = [Kind::TurnArea, Kind::Bars, Kind::Pills, Kind::Heat];

/// #79: the older turns' slot is grey and has no mark of its own.
#[test]
fn the_fold_is_grey_and_plain_in_every_turn_chart() {
    let t = Theme::DARK;
    for kind in PER_TURN {
        for rows in [1u16, 5] {
            let mut plain = per_turn(kind, &[0.6, 0.5, 0.9, 1.0], 1.0);
            plain.series[0].points[0].role = Some(Role::Crit);
            let mut fold = plain.clone();
            fold.fold = Some(1.0);
            let cells = |s: &ChartSpec| render_cells(s, 12, rows, &t);
            let (a, b) = (cells(&plain), cells(&fold));
            let mut grey = 0;
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                if i % 12 >= 3 {
                    assert_eq!(a, b, "{kind:?} at {rows}: cell {i}");
                } else if b.ch != ' ' {
                    assert_eq!(b.fg, Some(t.dim), "{kind:?} at {rows}: {b:?}");
                    assert!(!"▚▖".contains(b.ch), "{kind:?} at {rows}: {b:?}");
                    grey += 1;
                }
            }
            assert!(grey >= 2, "{kind:?} at {rows}");
        }
    }
}

#[test]
fn a_fold_pill_shows_its_share() {
    for (y, ch) in [(0.0, "▁"), (0.5, "▄"), (1.0, "█")] {
        let mut s = per_turn(Kind::Pills, &[y, 1.0], 1.0);
        s.fold = Some(1.0);
        assert_eq!(columns(&s, 6, 1)[0], ch, "{y}");
    }
}

/// Four turns, the last two past a limit of 300 on an axis to 500.
fn past_the_limit() -> ChartSpec {
    let mut s = per_turn(Kind::TurnArea, &[100.0, 290.0, 310.0, 412.0], 500.0);
    s.thresholds.push(Threshold {
        name: String::new(),
        y: 300.0,
        role: Role::Warn,
    });
    for i in [2, 3] {
        s.series[0].points[i].role = Some(Role::Warn);
        s.markers
            .push(marker("past_watch", i as f64 + 1.0, None, Role::Warn));
    }
    s
}

#[test]
fn turn_area_marks_the_watch_line_without_colour() {
    let t = Theme::DARK;
    let cells = render_cells(&past_the_limit(), 12, 5, &t);
    let text = glyphs(&cells, 12);
    assert_eq!(
        text.split('\n').collect::<Vec<_>>(),
        [
            "       • ▁▁ ",
            "━ ━ ━ ▁▁ █• ",
            "   ▇▇ ██ ██ ",
            "   ██ ██ ██ ",
            "██ ██ ██ ██ "
        ]
        .map(|r| r.to_string())
    );
    // The dashes stop a cell before the label beside the chart.
    let short = per_turn(Kind::TurnArea, &[10.0, 10.0, 500.0], 500.0);
    let limited = ChartSpec {
        thresholds: past_the_limit().thresholds,
        ..short
    };
    let short = ChartSpec {
        x: axis(1.0, 5.0),
        ..limited
    };
    assert_eq!(columns(&short, 15, 5)[14], "     ");
    for row in cells.chunks(12) {
        let warn = |c: &Cell| c.ch != '━' && c.fg == Some(t.warn);
        assert!(!row[..6].iter().any(warn), "{row:?}");
    }
    assert_eq!(cells[4 * 12 + 9].fg, Some(t.warn));
    // A column that reaches the top row holds the mark, on its colour.
    let cell = cells[12 + 10];
    assert_eq!((cell.ch, cell.bg), ('•', Some(t.warn)));
    // In one row nothing but the columns and the mark.
    assert_eq!(columns(&past_the_limit(), 8, 1).concat(), "▂▂▅▅▅•▇•");
}

#[test]
fn turn_area_at_the_act_line_is_a_checker() {
    let mut s = past_the_limit();
    s.series[0].points[3].role = Some(Role::Crit);
    assert_eq!(columns(&s, 12, 5)[9], " ▚▚▚▚");
}

/// The page's four charts read as one: a turn is in the same columns in each.
#[test]
fn the_turn_axis_is_the_same_in_every_kind() {
    for (n, cols) in [(15usize, 45u16), (14, 56), (12, 24), (1, 3)] {
        let painted = |kind| -> Vec<bool> {
            columns(&per_turn(kind, &vec![1.0; n], 1.0), cols, 1)
                .iter()
                .map(|c| c != " ")
                .collect()
        };
        for kind in PER_TURN {
            assert_eq!(
                painted(kind),
                painted(Kind::Bars),
                "{kind:?}: {n} in {cols}"
            );
        }
    }
}

#[test]
fn a_line_charts_parts_are_told_apart_without_colour() {
    // Turns 0 to 10 of 20: an area at 6 of 8 over a band whose top would
    // sit on a cell edge, a forecast to 7, a limit above, a compaction at 4.
    let mut s = ChartSpec::new(Kind::AreaForecast, axis(0.0, 20.0), axis(0.0, 8.0));
    s.series.push(series(
        Role::Accent,
        vec![point(0.0, 6.0), point(10.0, 6.0)],
    ));
    s.series
        .push(series(Role::S0, vec![point(0.0, 2.0), point(10.0, 2.0)]));
    s.forecast = Some(Forecast {
        from: point(10.0, 6.0),
        to: point(20.0, 7.0),
        low: 6.0,
        high: 7.0,
        role: Role::Accent,
    });
    s.thresholds.push(Threshold {
        name: String::new(),
        y: 7.5,
        role: Role::Warn,
    });
    s.markers.push(Marker {
        y: Some(5.9),
        ..marker("compaction", 4.0, None, Role::Crit)
    });
    let c = columns(&s, 20, 8);
    // Even and odd columns: the limit is on the odd ones only.
    assert_eq!(c[0], "  ████▇█", "the area over a band that ends in a gap");
    assert_eq!(c[1], "━ ████▇█");
    assert_eq!(c[4], "  ┃┃┃┃┃┃", "the compaction");
    // Every second column of what is only expected, none of it like the area.
    assert!(
        c[12].trim_start().chars().skip(1).all(|g| g == '█'),
        "{c:?}"
    );
    assert_eq!(c[13], "━       ");
    assert_eq!(c[17], "━       ");
    assert!(c[18].contains('█'));
}

/// A marker on a bar that leaves no row free takes one of the bar's cells and
/// leaves it the others, so what the turn cost is still there.
#[test]
fn a_marked_bar_keeps_its_height() {
    let marked = |values: &[f64], cols: u16, rows: u16| {
        let mut b = bars(values, 8.0);
        for i in 0..values.len() {
            b.markers
                .push(marker("over_200k", i as f64 + 1.0, None, Role::Warn));
        }
        b.series[0].points[1].role = Some(Role::Crit);
        columns(&b, cols, rows)
    };
    // Two cells a turn and one of gap, in one row: a pane under 60 columns.
    let c = marked(&[8.0, 8.0, 2.0], 9, 1);
    assert_eq!(c, ["█", "━", " ", "▚", "━", " ", "▂", "━", " "]);
    // In eight rows only the bar that reaches the top one shares it.
    let c = marked(&[8.0, 1.0, 7.0], 9, 8);
    assert_eq!((&c[0][..], &c[1][..]), ("████████", "━███████"));
    assert_eq!((&c[6][..], &c[7][..]), ("━███████", "━███████"));
    // One cell a turn: the mark, on the bar's colour.
    let mut b = bars(&[8.0], 8.0);
    b.markers.push(marker("over_200k", 1.0, None, Role::Warn));
    let t = Theme::DARK;
    let cell = render_cells(&b, 1, 1, &t)[0];
    assert_eq!(
        (cell.ch, cell.fg, cell.bg),
        ('━', Some(t.warn), Some(t.accent))
    );
}

/// The cache strip in one row: the pill beside its mark, as the key shows it.
#[test]
fn a_marked_pill_in_one_row_keeps_a_cell() {
    let mut p = ChartSpec::new(Kind::Pills, axis(1.0, 2.0), axis(0.0, 1.0));
    p.series
        .push(series(Role::Ok, vec![point(1.0, 1.0), point(2.0, 1.0)]));
    p.markers
        .push(marker("thinking_dropped", 2.0, None, Role::Warn));
    assert_eq!(columns(&p, 6, 1), ["█", "█", " ", "█", "━", " "]);
    let t = Theme::DARK;
    let cell = render_cells(&p, 2, 1, &t)[1];
    assert_eq!((cell.ch, cell.fg, cell.bg), ('━', Some(t.warn), Some(t.ok)));
}

/// In one row a limit has no height to show, so it leaves the line alone and
/// is drawn where nothing else is.
#[test]
fn a_limit_in_one_row_does_not_cover_the_line() {
    let mut s = ChartSpec::new(Kind::AreaForecast, axis(0.0, 8.0), axis(0.0, 8.0));
    s.series
        .push(series(Role::Accent, vec![point(0.0, 4.0), point(4.0, 4.0)]));
    s.thresholds.push(Threshold {
        name: String::new(),
        y: 7.0,
        role: Role::Warn,
    });
    assert_eq!(columns(&s, 8, 1).concat(), "▄▄▄▄ ━ ━");
}

/// A forecast one column wide is drawn whichever column that is, and a wider
/// one only in every second column.
#[test]
fn a_forecast_one_column_wide_is_drawn() {
    let drawn = |from: f64, to: f64| -> Vec<usize> {
        let mut s = ChartSpec::new(Kind::AreaForecast, axis(0.0, 10.0), axis(0.0, 8.0));
        s.series.push(series(
            Role::Accent,
            vec![point(0.0, 4.0), point(from, 4.0)],
        ));
        s.forecast = Some(Forecast {
            from: point(from, 4.0),
            to: point(to, 6.0),
            low: 5.0,
            high: 7.0,
            role: Role::Accent,
        });
        let c = columns(&s, 10, 8);
        (from as usize..10)
            .filter(|x| !c[*x].trim().is_empty())
            .collect()
    };
    assert_eq!(drawn(9.0, 10.0), [9], "an odd column");
    assert_eq!(drawn(8.0, 9.0), [8], "an even one");
    assert_eq!(drawn(5.0, 10.0), [6, 8], "every second of several");
}

#[test]
fn a_band_that_ends_inside_a_cell_shows_the_area_behind_it() {
    let mut s = ChartSpec::new(Kind::AreaForecast, axis(0.0, 4.0), axis(0.0, 8.0));
    s.series
        .push(series(Role::Accent, vec![point(0.0, 6.0), point(4.0, 6.0)]));
    s.series
        .push(series(Role::S0, vec![point(0.0, 1.5), point(4.0, 1.5)]));
    let t = Theme::DARK;
    let cells = render_cells(&s, 4, 8, &t);
    let at = |row: usize| cells[row * 4];
    let cell = |ch, fg, bg| Cell { ch, fg, bg };
    assert_eq!(at(7), cell('█', Some(t.s0), Some(t.s0)));
    assert_eq!(at(6), cell('▄', Some(t.s0), Some(t.accent)));
    assert_eq!(at(5), cell('█', Some(t.accent), Some(t.accent)));
}

/// A chart 8 rows high whose area and band end where these say, in eighths of
/// a cell from the bottom; the first column, top to bottom.
fn area_and_band(area: usize, band: usize) -> Vec<Cell> {
    let mut s = ChartSpec::new(Kind::AreaForecast, axis(0.0, 4.0), axis(0.0, 64.0));
    for (role, v) in [(Role::Accent, area), (Role::S0, band)] {
        let v = v as f64;
        s.series
            .push(series(role, vec![point(0.0, v), point(4.0, v)]));
    }
    let cells = render_cells(&s, 4, 8, &Theme::DARK);
    cells.into_iter().step_by(4).collect()
}

/// On a 1M window a cell row is 125k: the context and its fixed prefix end in
/// the same one for a whole short session, and the context must still show.
#[test]
fn an_area_that_ends_in_the_bands_cell_is_not_hidden() {
    let t = Theme::DARK;
    let cell = |ch, fg, bg| Cell { ch, fg, bg };
    // 110k over 41.4k: the band to the middle, the area above it.
    let both = cell('▀', Some(t.accent), Some(t.s0));
    assert_eq!(area_and_band(7, 3)[7], both);
    // The same a row up, over the band's full cell.
    let c = area_and_band(14, 12);
    assert_eq!(c[6], both);
    assert_eq!(c[7], cell('█', Some(t.s0), Some(t.s0)));
    // Two colours cannot say both nearly enough: the area, at its height.
    assert_eq!(area_and_band(4, 3)[7], cell('▄', Some(t.accent), None));
    assert_eq!(area_and_band(12, 9)[6], cell('▄', Some(t.accent), None));
    // The band is all there is of the area.
    assert_eq!(area_and_band(3, 3)[7], cell('▃', Some(t.s0), None));

    for area in 1..=64usize {
        for band in 1..area {
            let c = area_and_band(area, band);
            assert!(
                c.iter().any(|c| [c.fg, c.bg].contains(&Some(t.accent))),
                "{area} over {band}: {c:?}"
            );
            // Its top is never off by more than half a cell, in the
            // characters alone too.
            let top = c.iter().position(|c| c.ch != ' ').unwrap();
            let rise = "▁▂▃▄▅▆▇█".chars().position(|g| g == c[top].ch);
            let height = (7 - top) * 8 + rise.map_or(8, |n| n + 1);
            assert!(height.abs_diff(area) <= 4, "{area} over {band}: {c:?}");
        }
    }
}

/// Not every font draws `█` to the edges of its cell (a line spacing over 1
/// never does): with the background in the same colour no seam shows.
#[test]
fn a_full_cell_is_painted_to_its_edges() {
    let mut full = 0;
    for f in every() {
        for c in render_cells(&f.spec, f.cols, f.rows, &Theme::DARK) {
            assert!(c.ch != '█' || c.bg == c.fg, "{}: {c:?}", f.name);
            full += (c.ch == '█') as usize;
        }
    }
    assert!(full > 100, "{full}");
}

/// A composition with one segment per part, the last two free and held back.
fn composition(parts: &[(f64, Role)]) -> ChartSpec {
    let total = parts.iter().map(|p| p.0).sum();
    let mut s = ChartSpec::new(Kind::StackedBar, axis(0.0, total), axis(0.0, 1.0));
    for (v, role) in parts {
        s.series.push(series(*role, vec![point(0.0, *v)]));
    }
    s
}

#[test]
fn a_compositions_segments_are_countable_without_colour() {
    let spec = composition(&[
        (16.0, Role::S0),
        (8.0, Role::S1),
        (12.0, Role::Warn),
        (24.0, Role::S2),
        (1.0, Role::S0),
    ]);
    for cols in [61u16, 30, 100, 17] {
        let text = glyphs(&render_cells(&spec, cols, 1, &Theme::DARK), cols);
        // A segment ends at a cell that is not full: count those.
        let ends = text.chars().filter(|c| "▏▎▍▌▋▊▉".contains(*c)).count();
        assert_eq!(ends, 5, "{cols}: {text}");
    }
    // Free space and the reserve are neither a segment nor each other.
    let spec = composition(&[(30.0, Role::S0), (50.0, Role::Dim), (20.0, Role::Crit)]);
    let text = glyphs(&render_cells(&spec, 10, 1, &Theme::DARK), 10);
    assert_eq!(text, "██▉▁▁▁▁▁▚▚");
}

#[test]
fn the_free_space_is_no_mark() {
    for (_, t) in &PALETTES {
        let track = Cell {
            ch: '▁',
            fg: Some(t.track),
            bg: None,
        };
        let spec = composition(&[(30.0, Role::S0), (70.0, Role::Dim)]);
        let cells = render_cells(&spec, 10, 1, t);
        assert!(cells[3..].iter().all(|c| *c == track), "{cells:?}");
        let cells = render_cells(&progress(20.0, 100.0), 10, 1, t);
        assert!(cells[2..].iter().all(|c| *c == track), "{cells:?}");
        assert_ne!(cells[1], track);
    }
}

#[test]
fn cells_in_one_row_show_every_tool() {
    // Six tools, each called in a turn of its own; turn 7 has no call.
    let mut h = ChartSpec::new(Kind::Heat, axis(1.0, 7.0), axis(0.0, 1.0));
    for tool in 1..=6 {
        let points = (1..=7)
            .map(|x| point(x as f64, (x == tool) as u8 as f64))
            .collect();
        h.series.push(series(Role::Accent, points));
    }
    let text = glyphs(&render_cells(&h, 7, 1, &Theme::DARK), 7);
    assert_eq!(text, "██████ ");
    // Of tools that share the row, the one with the most calls is shown.
    h.y.to = 8.0;
    h.series[0].points[0].y = 8.0;
    h.series[1].points[0].y = 1.0;
    let text = glyphs(&render_cells(&h, 7, 1, &Theme::DARK), 7);
    assert_eq!(text, "█▁▁▁▁▁ ");
}

#[test]
fn picture_hashes_at_1x() {
    let mut out = String::new();
    for (palette, theme) in &PALETTES {
        for (set, fixtures) in [("poc", poc()), ("session-b", load("session-b.json"))] {
            for f in fixtures {
                let (w, h) = px(&f, 1);
                let rgba = render_rgba(&f.spec, w, h, theme);
                assert_eq!(rgba.len(), (w * h * 4) as usize);
                let name = &f.name;
                writeln!(out, "{palette} {set} {name} {w}x{h} {}", sha256(&rgba)).unwrap();
            }
        }
    }
    insta::assert_snapshot!("rgba_sha256_1x", out);
}

#[test]
fn the_light_picture_differs_from_the_dark_one() {
    for f in every() {
        let (w, h) = px(&f, 1);
        let picture = |t: &Theme| render_rgba(&f.spec, w, h, t);
        assert!(
            picture(&Theme::DARK) != picture(&Theme::LIGHT),
            "{}",
            f.name
        );
    }
}

/// `spec` as a picture of `cols` slots of 24 × 48 px, one `Vec` of pixels a
/// slot, drawn with every colour the same grey.
fn slots_in_grey(spec: &ChartSpec, slots: u32) -> Vec<Vec<u8>> {
    let g = (0x88, 0x88, 0x88);
    let grey = Theme {
        bg: g,
        track: g,
        plain: g,
        fg: g,
        dim: g,
        accent: g,
        ok: g,
        warn: g,
        crit: g,
        s0: g,
        s1: g,
        s2: g,
        accent_ramp: [g; STEPS],
        s1_ramp: [g; STEPS],
        warm_ramp: [g; STEPS],
        calm_ramp: [g; STEPS / 2],
    };
    let (w, h) = (slots * 24, 48);
    let rgba = render_rgba(spec, w, h, &grey);
    (0..slots)
        .map(|s| {
            (0..h)
                .flat_map(|y| (s * 24..(s + 1) * 24).map(move |x| (y * w + x) as usize * 4))
                .flat_map(|at| rgba[at..at + 4].to_vec())
                .collect()
        })
        .collect()
}

#[test]
fn pictures_tell_marks_apart_without_colour() {
    let apart = |what: &str, marks: Vec<Vec<u8>>, n: usize| {
        let kinds: std::collections::BTreeSet<_> = marks.iter().collect();
        assert_eq!(kinds.len(), n, "{what}");
    };
    let mut b = bars(&[5.0; 4], 8.0);
    b.series[0].points[1].role = Some(Role::Crit);
    b.series[0].points[2].role = Some(Role::S1);
    b.markers.push(marker("over_200k", 4.0, None, Role::Warn));
    apart("bars", slots_in_grey(&b, 4), 4);

    let mut p = ChartSpec::new(Kind::Pills, axis(1.0, 4.0), axis(0.0, 1.0));
    p.series.push(series(
        Role::Ok,
        (1..=4).map(|x| point(x as f64, 1.0)).collect(),
    ));
    p.series[0].points[1].role = Some(Role::Crit);
    p.series[0].points[2].role = Some(Role::Dim);
    p.markers
        .push(marker("thinking_dropped", 4.0, None, Role::Warn));
    apart("pills", slots_in_grey(&p, 4), 4);

    let mut h = ChartSpec::new(Kind::Heat, axis(1.0, 9.0), axis(0.0, 8.0));
    h.series.push(series(
        Role::Accent,
        (1..=9).map(|x| point(x as f64, x.min(8) as f64)).collect(),
    ));
    h.markers.push(marker("failed", 9.0, Some(0), Role::Crit));
    apart("heat", slots_in_grey(&h, 9), 9);

    // The reserve at the end of a composition, against a segment in its place.
    let plain = composition(&[(1.0, Role::S0), (1.0, Role::S1)]);
    let held = composition(&[(1.0, Role::S0), (1.0, Role::Crit)]);
    assert!(slots_in_grey(&plain, 4) != slots_in_grey(&held, 4));
}

#[test]
fn heat_pictures_grow_with_the_calls() {
    let mut h = ChartSpec::new(Kind::Heat, axis(1.0, 8.0), axis(0.0, 8.0));
    h.series.push(series(
        Role::Accent,
        (1..=8).map(|x| point(x as f64, x as f64)).collect(),
    ));
    let painted: Vec<usize> = slots_in_grey(&h, 8)
        .iter()
        .map(|s| s.chunks_exact(4).filter(|p| p[3] > 127).count())
        .collect();
    assert!(painted.windows(2).all(|w| w[1] > w[0]), "{painted:?}");
}

#[test]
fn the_widest_chart_at_2x_is_a_png_under_2_mib() {
    for f in every() {
        // 103 × the chart's rows at 2× of 8 × 16 px: the context chart
        // at full pane width is 1648 × 256.
        let wide = Fixture {
            cols: 103,
            ..f.clone()
        };
        let (w, h) = px(&wide, 2);
        let rgba = render_rgba(&wide.spec, w, h, &Theme::DARK);
        let png = encode_png(&rgba, w, h);
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "{}", f.name);
        assert!(png.len() < 2 << 20, "{}: {} bytes", f.name, png.len());
        // And it decodes back to the same pixels.
        assert!(decoded(&png, w, h) == rgba, "{}", f.name);
    }
}

/// A PNG's pixels as straight RGBA, its palette looked up.
fn decoded(png: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    assert_eq!((info.width, info.height), (w, h));
    assert_eq!(info.color_type, png::ColorType::Rgba);
    buf.truncate(info.buffer_size());
    buf
}

fn colours(rgba: &[u8]) -> BTreeMap<[u8; 4], u32> {
    let mut out = BTreeMap::new();
    for p in rgba.chunks_exact(4) {
        *out.entry([p[0], p[1], p[2], p[3]]).or_default() += 1;
    }
    out
}

/// The most bytes a PNG of at most 256 colours takes: one a pixel and one a
/// line, stored as they are, beside its palette. `pngBound` in
/// plugin/hooks/charts.ts counts on it.
fn png_bound(w: u32, h: u32) -> usize {
    let raw = (h * (w + 1)) as usize;
    raw + raw.div_ceil(65535) * 5 + 63 + (12 + 3 * 256) + (12 + 256)
}

#[test]
fn a_limited_picture_fits_a_palette_and_looks_the_same() {
    // What a colour puts on the screen: its channels times its alpha.
    let shown = |p: &[u8]| {
        let a = p[3] as i32;
        [
            p[0] as i32 * a / 255,
            p[1] as i32 * a / 255,
            p[2] as i32 * a / 255,
            a,
        ]
    };
    let mut limited = 0;
    for f in every() {
        for cols in [f.cols, 57, 103] {
            let wide = Fixture { cols, ..f.clone() };
            let (w, h) = px(&wide, 2);
            let before = render_rgba(&wide.spec, w, h, &Theme::DARK);
            let png = encode_png_limited(&before, w, h);
            assert!(png.len() <= png_bound(w, h), "{} {cols}", f.name);
            let after = decoded(&png, w, h);
            let (was, now) = (colours(&before), colours(&after));
            assert!(now.len() <= PALETTE_MAX, "{}: {}", f.name, now.len());
            if was.len() <= PALETTE_MAX {
                assert!(before == after, "{}: changed for nothing", f.name);
            } else {
                limited += 1;
                // The most used colour is untouched, and no pixel moves by
                // more than 4 of 255.
                let most = was.iter().max_by_key(|c| c.1).unwrap().0;
                assert!(now.contains_key(most), "{}", f.name);
                for (a, b) in before.chunks_exact(4).zip(after.chunks_exact(4)) {
                    let (a, b) = (shown(a), shown(b));
                    let off = (0..4).map(|k| (a[k] - b[k]).abs()).max().unwrap();
                    assert!(off <= 4, "{} {cols}: {a:?} became {b:?}", f.name);
                }
            }
        }
    }
    assert!(
        limited > 0,
        "no fixture has more than {PALETTE_MAX} colours"
    );
}

#[test]
fn a_picture_that_does_not_compress_takes_exactly_the_bound() {
    let (w, h) = (640u32, 256u32);
    let mut n = 1u32;
    let mut noise = |colours: u32| -> Vec<u8> {
        (0..w * h)
            .flat_map(|_| {
                n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let c = (n >> 16) % colours;
                [c as u8, (c >> 8) as u8, 7, 200]
            })
            .collect()
    };
    let rgba = noise(256);
    assert_eq!(colours(&rgba).len(), 256);
    assert_eq!(encode_png(&rgba, w, h).len(), png_bound(w, h));
    // More colours than a palette holds: limited, it still fits.
    let many = noise(5000);
    assert!(encode_png(&many, w, h).len() > png_bound(w, h));
    assert!(encode_png_limited(&many, w, h).len() <= png_bound(w, h));
}

/// Every label field (`name`, `unit`) set to `to`, wherever it is.
fn relabel(v: &mut serde_json::Value, to: &str) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if (k == "name" || k == "unit") && x.is_string() {
                    *x = serde_json::Value::String(to.to_string());
                } else {
                    relabel(x, to);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| relabel(x, to)),
        _ => {}
    }
}

#[test]
fn label_fields_are_never_drawn() {
    for f in every() {
        let (w, h) = px(&f, 1);
        let cells = render_cells(&f.spec, f.cols, f.rows, &Theme::DARK);
        let rgba = render_rgba(&f.spec, w, h, &Theme::DARK);
        for to in [
            "",
            "a much longer label that a renderer drawing text would show",
        ] {
            let mut v = serde_json::to_value(&f.spec).unwrap();
            relabel(&mut v, to);
            let other: ChartSpec = serde_json::from_value(v).unwrap();
            assert_ne!(other, f.spec, "{}: relabelled", f.name);
            assert_eq!(
                render_cells(&other, f.cols, f.rows, &Theme::DARK),
                cells,
                "{}",
                f.name
            );
            assert!(
                render_rgba(&other, w, h, &Theme::DARK) == rgba,
                "{}: picture moved with its labels",
                f.name
            );
        }
    }
}

#[test]
fn degenerate_specs_draw_an_empty_or_partial_chart_without_panicking() {
    for (_, theme) in &PALETTES {
        for f in every() {
            let mut empty = f.spec.clone();
            empty.series.clear();
            empty.markers.clear();
            empty.forecast = None;
            empty.thresholds.clear();
            let mut flat = f.spec.clone();
            flat.x.to = flat.x.from;
            flat.y.to = flat.y.from;
            let mut nan = f.spec.clone();
            nan.y.to = f64::NAN;
            let mut far = f.spec.clone();
            far.x.to = 1e300;
            for spec in [&empty, &flat, &nan, &far] {
                for (cols, rows) in [(1, 1), (3, 1), (f.cols, f.rows)] {
                    let cells = render_cells(spec, cols, rows, theme);
                    assert_eq!(cells.len(), cols as usize * rows as usize);
                    let rgba = render_rgba(spec, cols as u32 * 8, rows as u32 * 16, theme);
                    assert_eq!(rgba.len(), cols as usize * rows as usize * 8 * 16 * 4);
                }
            }
            // A non-finite spec draws nothing at all.
            let blank = render_cells(&nan, f.cols, f.rows, theme);
            assert!(blank
                .iter()
                .all(|c| c.ch == ' ' && c.fg.is_none() && c.bg.is_none()));
            assert!(render_rgba(&nan, 64, 32, theme).iter().all(|b| *b == 0));
            assert!(render_cells(&f.spec, 0, 4, theme).is_empty());
            assert!(render_cells(&f.spec, 4, 0, theme).is_empty());
            assert!(render_rgba(&f.spec, 0, 16, theme).is_empty());
        }
    }
}

#[test]
fn oversized_pictures_and_mismatched_buffers_are_refused() {
    let f = &poc()[0];
    assert!(render_rgba(&f.spec, 4096, (MAX_PIXELS / 4096 + 1) as u32, &Theme::DARK).is_empty());
    assert!(encode_png(&[0; 15], 2, 2).is_empty());
    assert!(encode_png(&[], 0, 0).is_empty());
    assert!(!encode_png(&[0; 16], 2, 2).is_empty());
}

/// The render budget: under 30 ms per chart, picture and PNG together, at
/// 2× and at full pane width. Timing means nothing in a debug build, so
/// this runs with `cargo test -p cctop-charts --release`.
#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "timing: run with cargo test -p cctop-charts --release"
)]
fn each_chart_renders_in_under_30_ms() {
    for f in every() {
        let wide = Fixture {
            cols: 103,
            ..f.clone()
        };
        let (w, h) = px(&wide, 2);
        let best = (0..5)
            .map(|_| {
                let t = std::time::Instant::now();
                let rgba = render_rgba(&wide.spec, w, h, &Theme::DARK);
                let png = encode_png_limited(&rgba, w, h);
                let cells = render_cells(&wide.spec, wide.cols, wide.rows, &Theme::DARK);
                assert!(!png.is_empty() && !cells.is_empty());
                t.elapsed()
            })
            .min()
            .unwrap();
        assert!(best.as_millis() < 30, "{}: {best:?}", wide.name);
    }
}

/// The native cells of every POC fixture, as the Raster takes them, pinned by
/// hash in `tests/fixtures/poc-cells.json`: `tests/pane/charts-wasm.test.ts`
/// checks the wasm's mode-1 text against the same hashes (#77).
/// `CCTOP_PINS_UPDATE=1 cargo test -p cctop-charts --test render` rewrites it.
#[test]
fn poc_cells_are_pinned() {
    let got: Vec<serde_json::Value> = poc()
        .iter()
        .map(|f| {
            let cells = cctop_charts::encode_cells(&render_cells(&f.spec, f.cols, f.rows, &Theme::DARK));
            serde_json::json!({"name": f.name, "cols": f.cols, "rows": f.rows, "sha256": sha256(&cells)})
        })
        .collect();
    let text = serde_json::to_string_pretty(&got).unwrap() + "\n";
    let pin = format!(
        "{}/tests/fixtures/poc-cells.json",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("CCTOP_PINS_UPDATE").is_some() {
        std::fs::write(&pin, &text).unwrap();
        return;
    }
    assert!(
        std::fs::read_to_string(&pin).unwrap_or_default() == text,
        "poc-cells.json is stale: run CCTOP_PINS_UPDATE=1 cargo test -p cctop-charts --test render"
    );
}

// -- #77: the engine's smaller PNG ------------------------------------------

#[test]
fn small_png_decodes_to_the_same_pixels() {
    for f in poc() {
        for scale in [1, 2] {
            let (w, h) = px(&f, scale);
            let rgba = render_rgba(&f.spec, w, h, &Theme::DARK);
            let small = encode_png_small(&rgba, w, h);
            let fast = encode_png_limited(&rgba, w, h);
            assert!(
                decoded(&small, w, h) == decoded(&fast, w, h),
                "{} @{scale}x",
                f.name
            );
        }
    }
}

#[test]
fn small_png_is_never_larger_than_the_fast_one() {
    let (mut small_total, mut fast_total) = (0, 0);
    for f in poc() {
        for scale in [1, 2] {
            let (w, h) = px(&f, scale);
            let rgba = render_rgba(&f.spec, w, h, &Theme::DARK);
            let (small, fast) = (
                encode_png_small(&rgba, w, h).len(),
                encode_png_limited(&rgba, w, h).len(),
            );
            assert!(small <= fast, "{} @{scale}x: {small} > {fast}", f.name);
            small_total += small;
            fast_total += fast;
        }
    }
    assert!(small_total < fast_total, "{small_total} vs {fast_total}");
}

#[test]
fn small_png_stays_under_the_bound() {
    for f in poc() {
        for scale in [1, 2] {
            let (w, h) = px(&f, scale);
            let rgba = render_rgba(&f.spec, w, h, &Theme::DARK);
            assert!(
                encode_png_small(&rgba, w, h).len() <= png_bound(w, h),
                "{} @{scale}x",
                f.name
            );
        }
    }
    // The noise of `a_picture_that_does_not_compress_takes_exactly_the_bound`.
    let (w, h) = (640u32, 256u32);
    let mut n = 1u32;
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|_| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let c = (n >> 16) % 256;
            [c as u8, (c >> 8) as u8, 7, 200]
        })
        .collect();
    assert!(encode_png_small(&rgba, w, h).len() <= png_bound(w, h));
}

/// #88: the Coach page's cost, `Warm` turns from 1 on an axis to `top`.
fn hill(values: &[f64], top: f64) -> ChartSpec {
    per_turn(Kind::Hill, values, top)
}

/// Turns that cost more and more: $0.46 to $2.33.
fn rising() -> Vec<f64> {
    (0..14).map(|i| 0.46 + 1.87 * i as f64 / 13.0).collect()
}

#[test]
fn a_hill_has_no_gaps() {
    let blanks = |s: &ChartSpec| {
        let cells = render_cells(s, 42, 9, &Theme::DARK);
        cells[8 * 42..].iter().filter(|c| c.ch == ' ').count()
    };
    let h = hill(&rising(), 2.33);
    let mut b = h.clone();
    b.kind = Kind::Bars;
    assert_eq!((blanks(&h), blanks(&b)), (0, 14));
    // Nor in a picture: every pixel just above the baseline is opaque, at a
    // width the turns do not divide evenly too.
    for w in [336u32, 341] {
        let rgba = render_rgba(&h, w, 144, &Theme::DARK);
        let row = 140 * w as usize * 4;
        for x in 0..w as usize {
            assert_eq!(rgba[row + x * 4 + 3], 255, "column {x} of {w}");
        }
    }
}

#[test]
fn a_hill_warms_with_its_height() {
    for (name, t) in &PALETTES {
        let cells = render_cells(&hill(&rising(), 2.33), 42, 9, t);
        let steps: Vec<usize> = (0..14)
            .map(|i| {
                let c = cells[8 * 42 + i * 3].fg.unwrap();
                let last = t.warm_ramp.iter().rposition(|r| *r == c);
                last.unwrap_or_else(|| panic!("{name}: {c:?} is not of the ramp"))
            })
            .collect();
        assert!(steps.windows(2).all(|w| w[0] <= w[1]), "{name}: {steps:?}");
        assert_eq!(steps[13], STEPS - 1, "{name}");
        assert!(steps[0] < STEPS - 1, "{name}");
    }
}

/// While a chart's verdict is Good its highest value is not red, in cells and
/// in pictures, also as 256 colours; it still warms with its height.
#[test]
fn a_calm_chart_never_turns_red() {
    use cctop_charts::colour::{rgb_to_oklab, xterm256};
    let hue = |c: Rgb| {
        let [_, a, b] = rgb_to_oklab(c);
        b.atan2(a).to_degrees()
    };
    for (name, t) in &PALETTES {
        for kind in [Kind::Bars, Kind::Hill, Kind::Heat] {
            let mut s = per_turn(kind, &rising(), 2.33);
            let shown = |s: &ChartSpec| -> Vec<Rgb> {
                let cells = render_cells(s, 42, 1, t);
                cells.iter().filter_map(|c| c.fg).collect()
            };
            let is_red = |c: &Rgb| hue(xterm256(*c).1) < 35.0;
            assert!(shown(&s).iter().any(is_red), "{name} {kind:?}");
            let loud = render_rgba(&s, 336, 144, t);
            s.calm = true;
            let calm = shown(&s);
            assert!(!calm.iter().any(is_red), "{name} {kind:?}: {calm:?}");
            assert_ne!(calm.first(), calm.last(), "{name} {kind:?}");
            assert_ne!(render_rgba(&s, 336, 144, t), loud, "{name} {kind:?}");
            // A rebuild, a failure or a limit keeps its own colour.
            s.series[0].points[13].role = Some(Role::Crit);
            if kind != Kind::Heat {
                assert!(shown(&s).contains(&t.crit), "{name} {kind:?}");
            }
        }
    }
}

#[test]
fn a_hills_fold_is_grey() {
    let t = Theme::DARK;
    let plain = hill(&rising(), 2.33);
    let mut folded = plain.clone();
    folded.fold = Some(1.0);
    let (a, b) = (
        render_cells(&plain, 42, 9, &t),
        render_cells(&folded, 42, 9, &t),
    );
    assert_eq!(b[8 * 42].fg, Some(t.dim));
    for (i, (a, b)) in a.iter().zip(&b).enumerate() {
        if i % 42 < 3 {
            assert_eq!(a.ch, b.ch, "cell {i}");
            assert!(b.ch == ' ' || b.fg == Some(t.dim), "cell {i}: {b:?}");
        } else {
            assert_eq!(a, b, "cell {i}");
        }
    }
}

/// The turn after `/clear` stands on its own, at the scale of the hill.
#[test]
fn two_hills_on_one_axis_agree() {
    let eighths = |s: &ChartSpec, cols: u16| -> usize {
        let cells = render_cells(s, cols, 9, &Theme::DARK);
        let column = (0..9).map(|r| cells[r * cols as usize].ch);
        column
            .map(|ch| " ▁▂▃▄▅▆▇█".chars().position(|c| c == ch).unwrap())
            .sum()
    };
    let mut turns = rising();
    turns[0] = 0.53;
    let mut after = hill(&[0.53], 2.33);
    after.series[0].role = Role::Accent;
    assert_eq!(eighths(&after, 6), eighths(&hill(&turns, 2.33), 42));
    let cells = render_cells(&after, 6, 9, &Theme::DARK);
    assert_eq!(cells[8 * 6].fg, Some(Theme::DARK.accent));
}

/// Every chart as an SVG, on dark and on light (#82), an element a line.
#[test]
fn svg_per_chart() {
    for (palette, theme) in PALETTES {
        for f in poc() {
            let (w, h) = px(&f, 1);
            let svg = render_svg(&f.spec, w, h, &theme);
            assert!(!svg.is_empty() && svg.len() <= SVG_MAX, "{}", f.name);
            insta::assert_snapshot!(
                format!("svg_{}_{palette}", f.name),
                svg.replace("><", ">\n<")
            );
        }
    }
}

/// The largest box the pane has and the longest sessions a chart shows.
#[test]
fn an_svg_stays_under_the_limit() {
    for f in every() {
        let svg = render_svg(&f.spec, 512 * 8, 64 * 16, &Theme::DARK);
        assert!(!svg.is_empty(), "{}", f.name);
    }
    for kind in [Kind::Bars, Kind::Pills, Kind::TurnArea, Kind::Hill] {
        let values: Vec<f64> = (0..500).map(|i| 0.1 + f64::from(i % 7)).collect();
        let svg = render_svg(&per_turn(kind, &values, 8.0), 4096, 256, &Theme::DARK);
        assert!(!svg.is_empty() && svg.len() <= SVG_MAX, "{kind:?}");
    }
    // Past it there is none, not half of one.
    let many = per_turn(Kind::Bars, &vec![1.0; 5_000], 1.0);
    assert_eq!(render_svg(&many, 4096, 256, &Theme::DARK), "");
    assert_eq!(render_svg(&bars(&[1.0], 1.0), 0, 16, &Theme::DARK), "");
}

/// Only shapes in the theme's colours: nothing that runs, loads, blends one
/// colour into another or moves.
#[test]
fn an_svg_holds_only_plain_shapes() {
    for (_, theme) in PALETTES {
        for f in every() {
            let (w, h) = px(&f, 1);
            let svg = render_svg(&f.spec, w, h, &theme);
            for word in [
                "radient", "script", "href", "<text", "animat", "style", "NaN", "inf",
            ] {
                assert!(!svg.contains(word), "{} has {word}", f.name);
            }
            assert_eq!(svg.matches('"').count() % 2, 0);
        }
    }
    let mut nan = bars(&[1.0], 1.0);
    nan.y.to = f64::NAN;
    let empty = render_svg(&nan, 80, 16, &Theme::DARK);
    assert!(empty.starts_with("<svg ") && !empty.contains("<path"));
}
