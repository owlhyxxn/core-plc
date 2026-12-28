use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, TimeZone, Utc};
#[cfg(target_os = "windows")]
use chrono::{Datelike, Timelike};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsClock {
    Utc,
    Local,
}

#[cfg(target_os = "linux")]
pub fn set_system_time(dt: &DateTime<Utc>, _clock: WindowsClock) -> Result<(), crate::error::Error> {
    let ts = libc::timespec {
        tv_sec: dt.timestamp(),
        tv_nsec: dt.timestamp_subsec_nanos() as _,
    };
    let ret = unsafe { libc::clock_settime(libc::CLOCK_REALTIME, &ts) };
    if ret != 0 {
        let e = std::io::Error::last_os_error();
        return Err(crate::error::Error::Internal(format!(
            "clock_settime failed: {} (root or CAP_SYS_TIME required)",
            e
        )));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn set_system_time(dt: &DateTime<Utc>, clock: WindowsClock) -> Result<(), crate::error::Error> {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::{SetLocalTime, SetSystemTime};

    let st = SYSTEMTIME {
        wYear: dt.year() as u16,
        wMonth: dt.month() as u16,
        wDayOfWeek: 0,
        wDay: dt.day() as u16,
        wHour: dt.hour() as u16,
        wMinute: dt.minute() as u16,
        wSecond: dt.second() as u16,
        wMilliseconds: dt.timestamp_subsec_millis() as u16,
    };

    let (name, ok) = match clock {
        WindowsClock::Utc => ("SetSystemTime", unsafe { SetSystemTime(&st) }),
        WindowsClock::Local => ("SetLocalTime", unsafe { SetLocalTime(&st) }),
    };
    if ok == 0 {
        let e = std::io::Error::last_os_error();
        return Err(crate::error::Error::Internal(format!(
            "{} failed: {} (administrator required)",
            name, e
        )));
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn set_system_time(_dt: &DateTime<Utc>, _clock: WindowsClock) -> Result<(), crate::error::Error> {
    Err(crate::error::Error::Internal(
        "set_system_time is only available on Linux and Windows".to_string(),
    ))
}

pub fn resolve_offset_hours(config: &crate::config::TimeSyncConfig) -> i32 {
    if let Some(h) = config.offset_hours {
        return h;
    }
    if let Some(ref c) = config.country {
        return country_to_offset_hours(c);
    }
    9
}

fn country_to_offset_hours(code: &str) -> i32 {
    match code.to_uppercase().as_str() {
        "KR" | "JP" => 9,
        "CN" | "TW" | "SG" | "HK" => 8,
        "TH" | "VN" | "ID" => 7,
        "IN" => 5,
        "DE" | "FR" | "IT" | "ES" => 1,
        "GB" | "IE" => 0,
        "US" => -5,
        _ => 0,
    }
}

pub fn components_to_datetime(
    components: [u16; 7],
    offset_hours: i32,
) -> Result<DateTime<Utc>, crate::error::Error> {
    let [year, month, day, hour, minute, second, millis] = components.map(u32::from);
    let date = NaiveDate::from_ymd_opt(year as i32, month, day)
        .ok_or_else(|| crate::error::Error::InvalidRequest("invalid date from PLC".to_string()))?;
    let time = NaiveTime::from_hms_milli_opt(hour, minute, second, millis)
        .ok_or_else(|| crate::error::Error::InvalidRequest("invalid time from PLC".to_string()))?;
    let naive = date.and_time(time);
    let offset_secs = offset_hours.saturating_mul(3600);
    let tz = FixedOffset::east_opt(offset_secs)
        .ok_or_else(|| crate::error::Error::Internal("invalid timezone offset".to_string()))?;
    let local = tz
        .from_local_datetime(&naive)
        .single()
        .ok_or_else(|| crate::error::Error::InvalidRequest("ambiguous local time".to_string()))?;
    Ok(local.with_timezone(&Utc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plc_local_time_is_converted_to_utc() {
        let dt = components_to_datetime([2026, 2, 11, 16, 55, 30, 250], 9).unwrap();
        assert_eq!(dt.to_rfc3339(), "2026-02-11T07:55:30.250+00:00");
    }

    #[test]
    fn invalid_plc_time_is_rejected() {
        assert!(components_to_datetime([2026, 13, 1, 0, 0, 0, 0], 9).is_err());
        assert!(components_to_datetime([2026, 1, 1, 24, 0, 0, 0], 9).is_err());
        assert!(components_to_datetime([0; 7], 9).is_err());
    }
}
