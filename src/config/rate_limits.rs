use std::fmt;
use std::num::NonZeroU32;
use std::str::FromStr;

use laravel::config::Section;
use laravel::rate_limit::Limit;

/// How often each person may call the API and start bulk resends, the same through the API and
/// agents.
#[derive(Debug, Clone, Section)]
pub struct RateLimits {
    /// Across `/api` and `/mcp`.
    #[env("API_REQUESTS_PER_MINUTE", default = PerMinute::new(120))]
    pub api: PerMinute,
    /// On top of the API's own limit.
    #[env("BULK_RESENDS_PER_MINUTE", default = PerMinute::new(10))]
    pub bulk_resends: PerMinute,
}

/// A limit of at least one a minute, since zero would turn the feature off rather than limit it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerMinute(NonZeroU32);

impl PerMinute {
    const fn new(max: u32) -> Self {
        match NonZeroU32::new(max) {
            Some(max) => Self(max),
            None => panic!("a limit is at least 1"),
        }
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }

    pub fn limit(self) -> Limit {
        Limit::per_minute(self.get())
    }
}

impl FromStr for PerMinute {
    type Err = NotAPerMinuteLimit;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        value.trim().parse().map(Self).map_err(|_| NotAPerMinuteLimit)
    }
}

#[derive(Debug)]
pub struct NotAPerMinuteLimit;

impl fmt::Display for NotAPerMinuteLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("set it to a whole number of 1 or more, or leave it out for the default")
    }
}
