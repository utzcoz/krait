// SPDX-License-Identifier: GPL-3.0-only

fn is_leap_year(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

fn parse_month(token: &str) -> Option<u32> {
    let lower = token.to_ascii_lowercase();
    match lower.get(..3)? {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn parse_hms(token: &str) -> Option<(u32, u32, u32)> {
    let mut parts = token.split(':');
    let h: u32 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let s_str = parts.next()?;
    let s_str = s_str.split('.').next().unwrap_or(s_str);
    let s: u32 = s_str.parse().ok()?;
    if parts.next().is_some() || h > 23 || m > 59 || s > 60 {
        return None;
    }
    Some((h, m, s))
}

fn parse_tz_offset_secs(token: &str) -> Option<i64> {
    let upper = token.to_ascii_uppercase();
    match upper.as_str() {
        "GMT" | "UTC" | "UT" | "Z" => return Some(0),
        "EST" => return Some(-5 * 3600),
        "EDT" => return Some(-4 * 3600),
        "CST" => return Some(-6 * 3600),
        "CDT" => return Some(-5 * 3600),
        "MST" => return Some(-7 * 3600),
        "MDT" => return Some(-6 * 3600),
        "PST" => return Some(-8 * 3600),
        "PDT" => return Some(-7 * 3600),
        _ => {}
    }
    let bytes = upper.as_bytes();
    if bytes.len() >= 5 && (bytes[0] == b'+' || bytes[0] == b'-') {
        let sign: i64 = if bytes[0] == b'+' { 1 } else { -1 };
        let rest = &upper[1..];
        if !rest.is_ascii() {
            return None;
        }
        let (hh, mm) = if let Some((h_s, m_s)) = rest.split_once(':') {
            (h_s.parse::<u32>().ok()?, m_s.parse::<u32>().ok()?)
        } else if rest.len() == 4 {
            (
                rest[..2].parse::<u32>().ok()?,
                rest[2..].parse::<u32>().ok()?,
            )
        } else {
            return None;
        };
        if hh <= 23 && mm <= 59 {
            return Some(sign * (i64::from(hh) * 3600 + i64::from(mm) * 60));
        }
    }
    None
}

fn normalize_two_digit_year(y: i64) -> i64 {
    if (0..70).contains(&y) {
        2000 + y
    } else if (70..100).contains(&y) {
        1900 + y
    } else {
        y
    }
}

fn build_epoch(year: i64, month: u32, day: u32, h: u32, m: u32, s: u32, tz_offset: i64) -> i64 {
    if !(-9999..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
    {
        return -1;
    }
    let days = days_from_civil(year, month, day);
    days * 86_400 + i64::from(h) * 3600 + i64::from(m) * 60 + i64::from(s) - tz_offset
}

fn parse_iso8601(s: &str) -> Option<i64> {
    let s = s.trim();
    let sep = s.find(['T', 't', ' '])?;
    let date_part = &s[..sep];
    let time_tz = s[sep + 1..].trim();
    let mut dparts = date_part.split('-');
    let year: i64 = dparts.next()?.parse().ok()?;
    let month: u32 = dparts.next()?.parse().ok()?;
    let day: u32 = dparts.next()?.parse().ok()?;
    if dparts.next().is_some() || date_part.len() < 8 {
        return None;
    }
    let (time_part, tz_offset) = if let Some(t) = time_tz.strip_suffix(['Z', 'z']) {
        (t, 0i64)
    } else if let Some(idx) = time_tz.rfind(['+', '-']) {
        (&time_tz[..idx], parse_tz_offset_secs(&time_tz[idx..])?)
    } else {
        (time_tz, 0i64)
    };
    let (h, m, sec) = parse_hms(time_part)?;
    let epoch = build_epoch(year, month, day, h, m, sec, tz_offset);
    if epoch == -1 {
        None
    } else {
        Some(epoch)
    }
}

pub fn parse_curl_date(input: &str) -> i64 {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return -1;
    }

    if let Some(epoch) = parse_iso8601(trimmed) {
        return epoch;
    }

    let cleaned = trimmed.replace(',', " ");
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.is_empty() {
        return -1;
    }

    let start = if matches!(
        tokens[0].to_ascii_lowercase().as_str(),
        "mon"
            | "monday"
            | "tue"
            | "tuesday"
            | "wed"
            | "wednesday"
            | "thu"
            | "thursday"
            | "fri"
            | "friday"
            | "sat"
            | "saturday"
            | "sun"
            | "sunday"
    ) {
        1
    } else {
        0
    };
    let t = &tokens[start..];

    // RFC 2822: 06 Nov 1994 08:49:37 GMT
    if t.len() >= 4 {
        if let (Ok(day), Some(month), Ok(raw_year), Some((h, m, s))) = (
            t[0].parse::<u32>(),
            parse_month(t[1]),
            t[2].parse::<i64>(),
            parse_hms(t[3]),
        ) {
            let year = normalize_two_digit_year(raw_year);
            let tz = t.get(4).and_then(|z| parse_tz_offset_secs(z)).unwrap_or(0);
            return build_epoch(year, month, day, h, m, s, tz);
        }
    }

    // RFC 850: 06-Nov-94 08:49:37 GMT
    if t.len() >= 2 && t[0].contains('-') {
        let mut dparts = t[0].split('-');
        if let (Some(ds), Some(ms), Some(ys), None) =
            (dparts.next(), dparts.next(), dparts.next(), dparts.next())
        {
            if let (Ok(day), Some(month), Ok(raw_year), Some((h, m, s))) = (
                ds.parse::<u32>(),
                parse_month(ms),
                ys.parse::<i64>(),
                parse_hms(t[1]),
            ) {
                let year = normalize_two_digit_year(raw_year);
                let tz = t.get(2).and_then(|z| parse_tz_offset_secs(z)).unwrap_or(0);
                return build_epoch(year, month, day, h, m, s, tz);
            }
        }
    }

    // ANSI C asctime: Nov  6 08:49:37 1994
    if t.len() >= 4 {
        if let (Some(month), Ok(day), Some((h, m, s)), Ok(raw_year)) = (
            parse_month(t[0]),
            t[1].parse::<u32>(),
            parse_hms(t[2]),
            t[3].parse::<i64>(),
        ) {
            let year = normalize_two_digit_year(raw_year);
            let tz = t.get(4).and_then(|z| parse_tz_offset_secs(z)).unwrap_or(0);
            return build_epoch(year, month, day, h, m, s, tz);
        }
    }

    -1
}
