//! Numbers in large digits, five rows high: two cells make a pixel, so a digit
//! is six cells wide. The Coach page's `5x` (#88) and the Advisor page's
//! `$1.80` (#93) are drawn from this one set, in the approved drawings' shapes.

/// The rows of a glyph; `$` has half cells of its own.
const GLYPHS: [(char, [&str; 5]); 14] = [
    ('0', ["###", "# #", "# #", "# #", "###"]),
    ('1', ["## ", " # ", " # ", " # ", "###"]),
    ('2', ["###", "  #", "###", "#  ", "###"]),
    ('3', ["###", "  #", "###", "  #", "###"]),
    ('4', ["# #", "# #", "###", "  #", "  #"]),
    ('5', ["###", "#  ", "###", "  #", "###"]),
    ('6', ["###", "#  ", "###", "# #", "###"]),
    ('7', ["###", "  #", "  #", "  #", "  #"]),
    ('8', ["###", "# #", "###", "# #", "###"]),
    ('9', ["###", "# #", "###", "  #", "###"]),
    ('.', [" ", " ", " ", " ", "#"]),
    ('k', ["#  ", "# #", "## ", "# #", "# #"]),
    ('M', ["#   #", "## ##", "# # #", "#   #", "#   #"]),
    ('x', ["   ", "   ", "# #", " # ", "# #"]),
];
const DOLLAR: [&str; 5] = ["▄▄██▄▄", "██▀▀▀▀", "██████", "▄▄▄▄██", "▀▀██▀▀"];

/// `text` in rows of one width, two cells between its characters; `None` when
/// one of them has no large form.
pub fn art(text: &str) -> Option<[String; 5]> {
    let mut rows: [String; 5] = Default::default();
    for (i, c) in text.chars().enumerate() {
        let own = GLYPHS
            .iter()
            .find(|(of, _)| *of == c)
            .map(|(_, rows)| *rows);
        let glyph = match own {
            Some(pixels) => pixels.map(|r| r.replace('#', "██").replace(' ', "  ")),
            None if c == '$' => DOLLAR.map(String::from),
            None => return None,
        };
        for (row, glyph) in rows.iter_mut().zip(glyph) {
            if i > 0 {
                row.push_str("  ");
            }
            row.push_str(&glyph);
        }
    }
    (!text.is_empty()).then_some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_art_is_the_drawings() {
        let want = [
            "▄▄██▄▄  ████        ██████  ██████",
            "██▀▀▀▀    ██        ██  ██  ██  ██",
            "██████    ██        ██████  ██  ██",
            "▄▄▄▄██    ██        ██  ██  ██  ██",
            "▀▀██▀▀  ██████  ██  ██████  ██████",
        ];
        assert_eq!(art("$1.80").unwrap(), want);
        assert_eq!(want[0].chars().count(), 34);
    }

    #[test]
    fn every_glyph_is_apart() {
        let all: Vec<char> = GLYPHS.iter().map(|g| g.0).chain(['$']).collect();
        let mut seen = std::collections::BTreeSet::new();
        for c in &all {
            assert!(seen.insert(art(&c.to_string()).unwrap()), "{c}");
        }
        for text in ["412k", "2.37M", "$125.00", "$1234.56", "950", "12x"] {
            let rows = art(text).unwrap();
            let wide = rows[0].chars().count();
            assert!(rows.iter().all(|r| r.chars().count() == wide), "{text}");
        }
        assert_eq!((art("—"), art("")), (None, None));
    }
}
