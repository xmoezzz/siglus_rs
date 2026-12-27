//! Cross-platform time helpers.
//!
//! wasm32-unknown-unknown does not support std::time::Instant::now() or
//! std::time::SystemTime::now(). Use this module anywhere runtime code needs
//! wall-clock or monotonic time.

pub use std::time::Duration;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use web_time::Instant;

#[cfg(all(
    not(all(target_arch = "wasm32", target_os = "unknown")),
    not(any(feature = "virtual-clock", feature = "embedded"))
))]
pub use std::time::Instant;

#[cfg(all(not(target_arch = "wasm32"), any(feature = "virtual-clock", feature = "embedded")))]
pub use virtual_clock::Instant;
#[cfg(feature = "virtual-clock")]
pub use virtual_clock::advance_virtual_clock;

/// A monotonic clock that only moves when told to, with the parts of
/// `std::time::Instant`'s API the engine uses: VM replays then run the same
/// on every machine and at any speed.
#[cfg(any(feature = "virtual-clock", feature = "embedded"))]
mod virtual_clock {
    use std::ops::{Add, AddAssign, Sub, SubAssign};
    #[cfg(feature = "virtual-clock")]
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    /// Nanoseconds since the virtual epoch; starts at one day so that
    /// subtracting small durations from `now()` stays valid.
    #[cfg(feature = "virtual-clock")]
    static NOW_NS: AtomicU64 = AtomicU64::new(86_400_000_000_000);

    #[cfg(feature = "virtual-clock")]
    pub fn advance_virtual_clock(by: Duration) {
        NOW_NS.fetch_add(by.as_nanos() as u64, Ordering::SeqCst);
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Instant(u64);

    impl Instant {
        pub fn now() -> Self {
            #[cfg(feature = "embedded")]
            if let Some(time) = super::HOST_MS.get() {
                return Self(86_400_000_000_000 + time * 1_000_000);
            }
            #[cfg(feature = "virtual-clock")]
            return Self(NOW_NS.load(Ordering::SeqCst));
            #[cfg(not(feature = "virtual-clock"))]
            {
                static EPOCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
                let elapsed = EPOCH.get_or_init(std::time::Instant::now).elapsed();
                Self(86_400_000_000_000 + elapsed.as_nanos() as u64)
            }
        }

        pub fn elapsed(&self) -> Duration {
            Self::now().saturating_duration_since(*self)
        }

        pub fn duration_since(&self, earlier: Self) -> Duration {
            self.saturating_duration_since(earlier)
        }

        pub fn saturating_duration_since(&self, earlier: Self) -> Duration {
            Duration::from_nanos(self.0.saturating_sub(earlier.0))
        }

        pub fn checked_duration_since(&self, earlier: Self) -> Option<Duration> {
            self.0.checked_sub(earlier.0).map(Duration::from_nanos)
        }

        pub fn checked_add(&self, d: Duration) -> Option<Self> {
            self.0.checked_add(d.as_nanos() as u64).map(Self)
        }

        pub fn checked_sub(&self, d: Duration) -> Option<Self> {
            self.0.checked_sub(d.as_nanos() as u64).map(Self)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Self;
        fn add(self, d: Duration) -> Self {
            self.checked_add(d).expect("virtual instant overflow")
        }
    }

    impl AddAssign<Duration> for Instant {
        fn add_assign(&mut self, d: Duration) {
            *self = *self + d;
        }
    }

    impl Sub<Duration> for Instant {
        type Output = Self;
        fn sub(self, d: Duration) -> Self {
            self.checked_sub(d).expect("virtual instant underflow")
        }
    }

    impl SubAssign<Duration> for Instant {
        fn sub_assign(&mut self, d: Duration) {
            *self = *self - d;
        }
    }

    impl Sub<Instant> for Instant {
        type Output = Duration;
        fn sub(self, other: Instant) -> Duration {
            self.saturating_duration_since(other)
        }
    }
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn unix_time_millis() -> u128 {
    let ms = js_sys::Date::now();
    if ms.is_finite() && ms > 0.0 {
        ms as u128
    } else {
        0
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn unix_time_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub fn unix_time_secs() -> u64 {
    (unix_time_millis() / 1000) as u64
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalTimeFields {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    /// 0 = Sunday, 6 = Saturday, matching Windows SYSTEMTIME.wDayOfWeek.
    pub weekday_sunday0: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millisecond: u32,
}

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn local_time_fields() -> LocalTimeFields {
    let now = js_sys::Date::new_0();
    LocalTimeFields {
        year: now.get_full_year() as i32,
        month: now.get_month() + 1,
        day: now.get_date(),
        weekday_sunday0: now.get_day(),
        hour: now.get_hours(),
        minute: now.get_minutes(),
        second: now.get_seconds(),
        millisecond: now.get_milliseconds(),
    }
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn local_time_fields() -> LocalTimeFields {
    use chrono::{Datelike, Timelike};

    let now = chrono::Local::now();
    LocalTimeFields {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        weekday_sunday0: now.weekday().num_days_from_sunday(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
        millisecond: now.timestamp_subsec_millis(),
    }
}

pub fn local_log_timestamp() -> String {
    let t = local_time_fields();
    format!(
        "[{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}]",
        year = t.year,
        month = t.month,
        day = t.day,
        hour = t.hour,
        minute = t.minute,
        second = t.second,
    )
}

// Scope the host clock to this call. Other sessions and the desktop player
// can share the same thread without observing a different game's time.
#[cfg(feature = "embedded")]
thread_local! {
    static HOST_MS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "embedded")]
pub(crate) struct ClockScope(Option<u64>);

#[cfg(feature = "embedded")]
pub(crate) fn enter_host(time: Option<u64>) -> ClockScope {
    ClockScope(HOST_MS.replace(time))
}

#[cfg(feature = "embedded")]
impl Drop for ClockScope {
    fn drop(&mut self) {
        HOST_MS.set(self.0);
    }
}
