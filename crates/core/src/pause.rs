//! Pausing alerts: the daemon keeps tracking new entries but holds back
//! reporting them until the pause ends.
//!
//! Saved in the state folder as `indefinite` or `until <unix seconds>`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// Until resumed.
    Indefinite,
    /// Until resumed or this time.
    Until(SystemTime),
}

impl Pause {
    /// A pause of `duration` from `now`, or until resumed when `None`.
    pub fn starting(now: SystemTime, duration: Option<Duration>) -> Self {
        match duration {
            Some(duration) => Self::Until(now + duration),
            None => Self::Indefinite,
        }
    }

    /// Whether the pause still holds at `now`.
    pub fn active(&self, now: SystemTime) -> bool {
        match self {
            Self::Indefinite => true,
            Self::Until(end) => now < *end,
        }
    }

    /// How long until the pause ends by itself: `None` for an indefinite
    /// pause, zero once it has ended.
    pub fn remaining(&self, now: SystemTime) -> Option<Duration> {
        match self {
            Self::Indefinite => None,
            Self::Until(end) => Some(end.duration_since(now).unwrap_or_default()),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        if text == "indefinite" {
            return Some(Self::Indefinite);
        }
        let seconds: u64 = text.strip_prefix("until ")?.trim().parse().ok()?;
        Some(Self::Until(UNIX_EPOCH + Duration::from_secs(seconds)))
    }

    pub fn to_text(&self) -> String {
        match self {
            Self::Indefinite => "indefinite\n".to_owned(),
            Self::Until(end) => {
                // Round up, so the pause never ends early.
                let since = end.duration_since(UNIX_EPOCH).unwrap_or_default();
                let seconds = since.as_secs() + u64::from(since.subsec_nanos() > 0);
                format!("until {seconds}\n")
            }
        }
    }
}

/// Reads a duration such as `90s`, `30m`, `2h`, `1d` or `1h30m`.
pub fn parse_duration(text: &str) -> Option<Duration> {
    let mut total = 0u64;
    let mut number = String::new();
    let mut any = false;
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 60 * 60,
            'd' => 24 * 60 * 60,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        total = total.checked_add(value.checked_mul(unit)?)?;
        number.clear();
        any = true;
    }
    (any && number.is_empty() && total > 0).then(|| Duration::from_secs(total))
}

/// A duration for people, to the minute: `1h 20m`, `45m`, `under a minute`.
pub fn format_duration(duration: Duration) -> String {
    if duration < Duration::from_secs(60) {
        return "under a minute".to_owned();
    }
    let minutes = duration.as_secs().div_ceil(60);
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    let parts: Vec<String> = [(days, "d"), (hours, "h"), (minutes, "m")]
        .into_iter()
        .filter(|(value, _)| *value > 0)
        .map(|(value, unit)| format!("{value}{unit}"))
        .collect();
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("90s"), Some(Duration::from_secs(90)));
        assert_eq!(parse_duration("30m"), Some(Duration::from_secs(1800)));
        assert_eq!(parse_duration("2h"), Some(Duration::from_secs(7200)));
        assert_eq!(parse_duration("1d"), Some(Duration::from_secs(86400)));
        assert_eq!(parse_duration("1h30m"), Some(Duration::from_secs(5400)));
    }

    #[test]
    fn rejects_bad_durations() {
        for text in ["", "30", "m", "1x", "1h30", "0m", "-1h", "1.5h"] {
            assert_eq!(parse_duration(text), None, "{text:?}");
        }
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(Duration::from_secs(20)), "under a minute");
        assert_eq!(format_duration(Duration::from_secs(45 * 60)), "45m");
        assert_eq!(format_duration(Duration::from_secs(80 * 60 + 5)), "1h 21m");
        assert_eq!(format_duration(Duration::from_secs(86400 + 60)), "1d 1m");
    }

    #[test]
    fn timed_pause_ends() {
        let now = UNIX_EPOCH + Duration::from_secs(1000);
        let pause = Pause::starting(now, Some(Duration::from_secs(60)));
        assert!(pause.active(now));
        assert_eq!(pause.remaining(now), Some(Duration::from_secs(60)));
        let later = now + Duration::from_secs(60);
        assert!(!pause.active(later));
        assert_eq!(pause.remaining(later), Some(Duration::ZERO));
    }

    #[test]
    fn indefinite_pause_holds() {
        let pause = Pause::starting(SystemTime::now(), None);
        assert!(pause.active(SystemTime::now() + Duration::from_secs(1 << 30)));
        assert_eq!(pause.remaining(SystemTime::now()), None);
    }

    #[test]
    fn text_round_trips() {
        let until = Pause::Until(UNIX_EPOCH + Duration::from_secs(1234));
        assert_eq!(until.to_text(), "until 1234\n");
        assert_eq!(Pause::parse(&until.to_text()), Some(until));
        assert_eq!(
            Pause::parse(&Pause::Indefinite.to_text()),
            Some(Pause::Indefinite)
        );
        assert_eq!(Pause::parse("whenever"), None);
    }
}
