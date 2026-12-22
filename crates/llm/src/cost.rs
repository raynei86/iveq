//! Token use and price. All amounts are millionths of a US dollar.

use iveq_types::ProviderKind;
use jiff::{Timestamp, civil::Weekday, tz::TimeZone};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    /// Includes cached tokens.
    pub input: u64,
    pub cached: u64,
    pub output: u64,
    pub estimated: bool,
}

/// Dollars per million tokens, which is the same as micros per token.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub input: f64,
    pub cached: f64,
    pub output: f64,
    /// DeepSeek's weekday peak hours cost this many times more.
    pub deepseek_peak: f64,
}

impl Price {
    pub fn cost_micros(&self, u: &Usage, at: Timestamp) -> i64 {
        let fresh = u.input.saturating_sub(u.cached) as f64;
        let base = fresh * self.input + u.cached as f64 * self.cached + u.output as f64 * self.output;
        let factor = if is_deepseek_peak(at) { self.deepseek_peak } else { 1.0 };
        (base * factor).round() as i64
    }
}

/// 01:00-04:00 and 06:00-10:00 UTC, Monday to Friday. Chinese public holidays are
/// off-peak too, but are not modelled, so estimates err on the high side.
pub fn is_deepseek_peak(at: Timestamp) -> bool {
    let at = at.to_zoned_datetime(TimeZone::UTC);
    !matches!(at.weekday(), Weekday::Saturday | Weekday::Sunday) && matches!(at.hour(), 1..4 | 6..10)
}

/// Built-in prices, checked 2026-12-22. `None` means the cost is unknown.
pub fn known_price(kind: ProviderKind, model: &str) -> Option<Price> {
    let p = |input, cached, output| Some(Price { input, cached, output, deepseek_peak: 2.0 });
    match (kind, model) {
        (ProviderKind::Deepseek, "deepseek-flash" | "deepseek-v4-flash") => p(0.15, 0.003, 0.6),
        (ProviderKind::Deepseek, "deepseek-v4-pro") => p(0.66, 0.022, 1.98),
        (ProviderKind::Ollama | ProviderKind::Local, _) => {
            Some(Price { input: 0.0, cached: 0.0, output: 0.0, deepseek_peak: 1.0 })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_input_and_peak_hours_change_the_cost() {
        let p = known_price(ProviderKind::Deepseek, "deepseek-flash").unwrap();
        let u = Usage { input: 1_000_000, cached: 500_000, output: 100_000, estimated: false };
        let at = |s: &str| s.parse::<Timestamp>().unwrap();
        assert_eq!(p.cost_micros(&u, at("2026-12-22T12:00:00Z")), 136_500);
        assert_eq!(p.cost_micros(&u, at("2026-12-22T02:00:00Z")), 273_000);
        assert_eq!(p.cost_micros(&u, at("2026-12-26T02:00:00Z")), 136_500); // Saturday
    }
}
