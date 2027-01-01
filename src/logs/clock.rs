use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    year: i64,
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    milli: u32,
    offset: i64,
}

impl Stamp {
    pub fn local(at: SystemTime) -> Self {
        let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
        let secs = since.as_secs() as i64;
        Self::new(secs, since.subsec_millis(), utc_offset(secs))
    }

    fn new(secs: i64, milli: u32, offset: i64) -> Self {
        let local = secs + offset;
        let rest = local.rem_euclid(86_400);
        let z = local.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        Self {
            year: yoe + era * 400 + i64::from(month <= 2),
            month,
            day: doy - (153 * mp + 2) / 5 + 1,
            hour: rest / 3600,
            minute: rest / 60 % 60,
            second: rest % 60,
            milli,
            offset,
        }
    }

    pub fn line(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            self.year, self.month, self.day, self.hour, self.minute, self.second, self.milli
        )
    }

    pub fn file(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }

    pub fn full(&self) -> String {
        let sign = if self.offset < 0 { '-' } else { '+' };
        let offset = self.offset.abs() / 60;
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC{sign}{:02}:{:02}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            offset / 60,
            offset % 60
        )
    }
}

#[cfg(unix)]
fn utc_offset(secs: i64) -> i64 {
    let time = secs as libc::time_t;
    let mut out: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&time, &mut out) }.is_null() {
        return 0;
    }
    out.tm_gmtoff as i64
}

#[cfg(windows)]
fn utc_offset(_secs: i64) -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    const DAYLIGHT: u32 = 2;
    let mut zone = TIME_ZONE_INFORMATION::default();
    let extra = match unsafe { GetTimeZoneInformation(&mut zone) } {
        u32::MAX => return 0,
        DAYLIGHT => zone.DaylightBias,
        _ => zone.StandardBias,
    };
    -i64::from(zone.Bias + extra) * 60
}

#[cfg(not(any(unix, windows)))]
fn utc_offset(_secs: i64) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_local_dates() {
        let winter = Stamp::new(1_798_918_265, 42, 3600);
        assert_eq!(winter.line(), "2027-01-02 20:31:05.042");
        assert_eq!(winter.file(), "2027-01-02_20-31-05");
        assert_eq!(winter.full(), "2027-01-02 20:31:05 UTC+01:00");
        let leap = Stamp::new(1_709_164_800, 0, -12_600);
        assert_eq!(leap.full(), "2024-02-28 20:30:00 UTC-03:30");
        assert_eq!(Stamp::new(0, 0, 0).line(), "1970-01-01 00:00:00.000");
    }
}
