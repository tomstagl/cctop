//! What following a tip saves (metric `advice_saving`): the one figure every
//! surface that names the tip prints. A rule sets it once, from what it saw;
//! what ranks the tips is another number (`crate::advisor::Saving`).
//! Dollars where the model has a price and they are a cent or more, else
//! tokens, else nothing: a figure is never made up. Always an estimate.

use crate::clock::Ages;
use crate::ui::fmt;
use crate::ui::State;
use crate::verdict::money;

/// How often it is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Per {
    Turn,
    Once,
    Hour,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Worth {
    Usd {
        usd: f64,
        per: Per,
    },
    Tokens {
        tokens: u64,
        per: Per,
    },
    /// `minutes`: read while the clock moves by the minute (src/clock.rs).
    Time {
        ms: i64,
        per: Per,
        minutes: bool,
    },
    /// A hard stop: a limit, lost work, a context that is cut.
    Avoids,
    Nothing,
}

/// Dollars that [`money`] writes as a cent or more.
pub fn is_shown(usd: f64) -> bool {
    usd >= 0.005
}

impl Worth {
    /// Dollars from a cent on, else tokens, else nothing.
    pub fn of(usd: Option<f64>, tokens: u64, per: Per) -> Worth {
        match usd.filter(|v| is_shown(*v)) {
            Some(usd) => Worth::Usd { usd, per },
            None if tokens > 0 => Worth::Tokens { tokens, per },
            None => Worth::Nothing,
        }
    }

    /// What a fresh start saves in each turn, from the session's one estimate
    /// (`cost_after_clear`), in tokens where the model has no price. Nothing
    /// where it is too little for the Coach to name it.
    pub fn fresh(state: &State) -> Worth {
        if let Some(f) = state.fresh_turn() {
            let usd = f.worth_showing().then(|| f.saving());
            return Worth::of(usd, 0, Per::Turn);
        }
        let less = state.fresh_tokens().map(|(last, fresh)| {
            let less = last.saturating_sub(fresh);
            if less >= last / 10 {
                less
            } else {
                0
            }
        });
        Worth::of(None, less.unwrap_or(0), Per::Turn)
    }

    /// `$1.80`, `412k`; none for a time, a hard stop and nothing.
    pub fn figure(&self) -> Option<String> {
        match *self {
            Worth::Usd { usd, .. } => Some(money(usd)),
            Worth::Tokens { tokens, .. } => Some(fmt::tokens(tokens)),
            _ => None,
        }
    }

    pub fn per(&self) -> Option<Per> {
        match *self {
            Worth::Usd { per, .. } | Worth::Tokens { per, .. } | Worth::Time { per, .. } => {
                Some(per)
            }
            _ => None,
        }
    }

    /// `≈$1.80/turn`, `~152k once`, `avoids a hard stop`; empty for nothing.
    pub fn short(&self) -> String {
        let figure = match *self {
            Worth::Avoids => return "avoids a hard stop".into(),
            Worth::Nothing => return String::new(),
            Worth::Usd { usd, .. } => format!("≈{}", money(usd)),
            Worth::Tokens { tokens, .. } => format!("~{}", fmt::tokens(tokens)),
            Worth::Time { ms, minutes, .. } => match ms {
                // `0:01` would hide what a hook takes.
                0..=9_999 if !minutes => format!("~{}", fmt::short_ms(ms as u64)),
                _ => format!("~{}", Ages { minutes }.long(ms)),
            },
        };
        match self.per() {
            Some(Per::Turn) => format!("{figure}/turn"),
            Some(Per::Hour) => format!("{figure}/hour"),
            _ => format!("{figure} once"),
        }
    }

    /// [`Worth::short`] where it stands alone: `saves ≈$1.80/turn`.
    pub fn said(&self) -> String {
        match self {
            Worth::Avoids | Worth::Nothing => self.short(),
            _ => format!("saves {}", self.short()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_says_what_it_saves() {
        use Per::{Hour, Once, Turn};
        let usd = |usd, per| Worth::Usd { usd, per };
        let tokens = |tokens, per| Worth::Tokens { tokens, per };
        let time = |ms, per, minutes| Worth::Time { ms, per, minutes };
        for (worth, short, figure) in [
            (usd(1.8, Turn), "≈$1.80/turn", Some("$1.80")),
            (usd(0.7, Once), "≈$0.70 once", Some("$0.70")),
            (usd(128.5, Hour), "≈$128.50/hour", Some("$128.50")),
            (tokens(152_000, Turn), "~152k/turn", Some("152k")),
            (tokens(950, Once), "~950 once", Some("950")),
            (tokens(2_400_000, Hour), "~2.40M/hour", Some("2.40M")),
            (time(549_000, Once, false), "~9:09 once", None),
            (time(12_000, Turn, false), "~0:12/turn", None),
            (time(1_400, Turn, false), "~1.4s/turn", None),
            (time(549_000, Once, true), "~9m once", None),
            (time(549_000, Hour, true), "~9m/hour", None),
        ] {
            assert_eq!(worth.short(), short);
            assert_eq!(worth.said(), format!("saves {short}"));
            assert_eq!(worth.figure().as_deref(), figure);
        }
        for (worth, said) in [(Worth::Avoids, "avoids a hard stop"), (Worth::Nothing, "")] {
            assert_eq!((worth.short(), worth.said()), (said.into(), said.into()));
            assert_eq!((worth.figure(), worth.per()), (None, None));
        }
        // From a cent on dollars, else tokens, else nothing.
        assert_eq!(Worth::of(Some(0.004), 900, Once), tokens(900, Once));
        assert_eq!(Worth::of(Some(0.01), 900, Once), usd(0.01, Once));
        assert_eq!(Worth::of(None, 900, Turn), tokens(900, Turn));
        assert_eq!(Worth::of(None, 0, Turn), Worth::Nothing);
        assert_eq!(Worth::of(Some(0.0), 0, Turn), Worth::Nothing);
    }

    /// Every turn's model without a price.
    fn unpriced(mut s: State) -> State {
        for t in &mut s.agg.turns {
            t.models = vec!["no-such-model".into()];
        }
        s
    }

    #[test]
    fn a_fresh_start_has_one_saving() {
        let s = crate::overview_page::tests_support::turns(14);
        let f = s.fresh_turn().unwrap();
        let usd = f.saving();
        let per = Per::Turn;
        assert_eq!(Worth::fresh(&s), Worth::Usd { usd, per });
        let (last, fresh) = s.fresh_tokens().unwrap();
        let tokens = last - fresh;
        assert!(tokens > 0);
        assert_eq!(Worth::fresh(&unpriced(s)), Worth::Tokens { tokens, per });
        // A small context saves next to nothing: the Coach names no saving
        // then, and tokens in its place would only look like one.
        let s = crate::overview_page::tests_support::session(&[30_000, 31_000]);
        assert!(!s.fresh_turn().unwrap().worth_showing());
        assert_eq!(Worth::fresh(&s), Worth::Nothing);
        let none = State::new(crate::metrics::Pricing::bundled());
        assert_eq!(Worth::fresh(&none), Worth::Nothing);
    }
}
