// SPDX-FileCopyrightText: The Qt Company Ltd.
// SPDX-FileCopyrightText: 2012 Vishesh Handa <me@vhanda.in>
// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When somebody has made a document. People and programs write that in many ways, and Qt knows more of them than anybody
//! needs. We read the usual ones, and leave the file to KDE's program when there is another one.
use super::found::{Stop, Value};
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};
use std::sync::OnceLock;

/// Where we are. It has to be known before we can't open files any more.
static HERE: OnceLock<TimeZone> = OnceLock::new();

pub fn prepare() {
    // The tests are always in the same place.
    let zone = || if cfg!(test) { TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3") } else { TimeZone::try_system() };
    HERE.get_or_init(|| zone().unwrap_or(TimeZone::unknown()));
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

fn digits(text: &str, count: usize) -> Option<i16> { Some(text).filter(|t| t.len() == count && t.bytes().all(|b| b.is_ascii_digit()))?.parse().ok() }

fn date(year: i16, month: i16, day: i16, time: [i16; 3], thousandths: i16) -> Option<DateTime> {
    let small = |n: i16| i8::try_from(n).ok();
    // Qt has no year 0, and a minute never has 61 seconds.
    DateTime::new(Some(year).filter(|y| *y > 0)?, small(month)?, small(day)?, small(time[0])?, small(time[1])?, small(time[2])?, i32::from(thousandths) * 1_000_000).ok()
}

/// `end` is what stands for the distance to the time in Greenwich.
fn value(time: DateTime, end: &str) -> Value {
    let short = time.strftime("%Y-%m-%dT%H:%M:%S");
    Value::Time(format!("{short}.{:03}{end}", time.millisecond()), format!("{short}{end}"))
}

/// A time on the clocks here. In spring there is an hour that doesn't exist, and Qt makes another one of it.
fn here(time: DateTime) -> Result<Value, Stop> {
    let zone = HERE.get().filter(|z| !z.is_unknown()).ok_or(Stop::Theirs)?;
    if matches!(zone.to_ambiguous_timestamp(time).offset(), AmbiguousOffset::Gap { .. }) { Err(Stop::Theirs) } else { Ok(value(time, "")) }
}

/// `D:20240102030405+01'00'`, as in PDF
pub fn of_pdf(text: &str) -> Result<Value, Stop> {
    let read = || {
        let number = |from: usize, count: usize| digits(text.get(from..from + count)?, count);
        let time = date(number(2, 4)?, number(6, 2)?, number(8, 2)?, [number(10, 2)?, number(12, 2)?, number(14, 2)?], 0)?;
        let (hours, minutes) = (number(17, 2)?, number(20, 2)?);
        let sign = text.get(16..17).filter(|s| matches!(*s, "+" | "-") && text.get(19..20) == Some("'") && hours < 14 && minutes < 60)?;
        Some((time, if hours + minutes == 0 { "Z".into() } else { format!("{sign}{hours:02}:{minutes:02}") }))
    };
    let (time, end) = read().ok_or(Stop::Theirs)?;
    // Qt takes it for a time here first.
    here(time)?;
    Ok(value(time, &end))
}

/// `Tue Jan  2 03:04:05 2024`, as in C
pub fn of_c(text: &str) -> Result<Value, Stop> {
    let read = || {
        let [_, month, day, time, year] = text.split(' ').filter(|p| !p.is_empty()).collect::<Vec<_>>()[..] else { return None };
        let month = MONTHS.iter().position(|m| *m == month)? + 1;
        let [hours, minutes, seconds] = time.split(':').map(|p| digits(p, 2)).collect::<Option<Vec<_>>>()?[..] else { return None };
        date(digits(year, 4)?, month as i16, digits(day, day.len().clamp(1, 2))?, [hours, minutes, seconds], 0)
    };
    here(read().ok_or(Stop::Theirs)?)
}

/// Nobody has a clock that is further away from the one in Greenwich.
fn distance(text: &str) -> Option<String> {
    let (hours, minutes) = match text.get(1..)? {
        t if t.len() == 5 && t.as_bytes()[2] == b':' => (t.get(..2)?, t.get(3..)?),
        t => (t.get(..2)?, t.get(2..)?),
    };
    let (hours, minutes) = (digits(hours, 2)?, digits(minutes, 2)?);
    let sign = text.get(..1).filter(|s| matches!(*s, "+" | "-") && hours < 14 && minutes < 60)?;
    Some(if hours + minutes == 0 { "Z".into() } else { format!("{sign}{hours:02}:{minutes:02}") })
}

/// `2024-01-02T03:04:05.678Z`, as in most documents, or only a part of it
pub fn of_document(text: &str) -> Result<Value, Stop> {
    let read = || {
        let number = |from: usize, count: usize| digits(text.get(from..from + count)?, count);
        let marks: String = text.bytes().filter(|b| !b.is_ascii_digit()).map(char::from).take(9).collect();
        // Where there isn't even a day, Qt takes the first one, and Greenwich.
        match (text.len(), &*marks) {
            (4, "") => return Some((date(number(0, 4)?, 1, 1, [0; 3], 0)?, Some("Z".into()))),
            (7, "-") => return Some((date(number(0, 4)?, number(5, 2)?, 1, [0; 3], 0)?, Some("Z".into()))),
            (10, "..") => return Some((date(number(6, 4)?, number(3, 2)?, number(0, 2)?, [0; 3], 0)?, Some("Z".into()))),
            (10, "--") => return Some((date(number(0, 4)?, number(5, 2)?, number(8, 2)?, [0; 3], 0)?, None)),
            _ => {}
        }
        if !marks.starts_with("--T::") || [4, 7, 10, 13, 16].iter().zip("--T::".chars()).any(|(at, mark)| text.get(*at..=*at) != mark.encode_utf8(&mut [0; 4]).get(..)) {
            return None;
        }
        let rest = text.get(19..)?;
        let end = rest.find(['Z', '+', '-']).unwrap_or(rest.len());
        let (part, zone) = rest.split_at(end);
        let thousandths = match part.strip_prefix('.') {
            None if part.is_empty() => 0,
            Some(part) if (1..=12).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit()) => {
                let first = digits(&format!("{part:0<3}")[..3], 3)?;
                match part.get(3..).unwrap_or_default().trim_end_matches('0') {
                    // Right in the middle, or the next second: nobody knows.
                    "5" => return None,
                    more if more.as_bytes().first().is_some_and(|b| *b >= b'5') => Some(first + 1).filter(|n| *n < 1000)?,
                    _ => first,
                }
            }
            _ => return None,
        };
        let time = date(number(0, 4)?, number(5, 2)?, number(8, 2)?, [number(11, 2)?, number(14, 2)?, number(17, 2)?], thousandths)?;
        Some((time, match zone { "" => None, "Z" => Some("Z".into()), zone => Some(distance(zone)?) }))
    };
    let (time, end) = read().ok_or(Stop::Theirs)?;
    end.map_or_else(|| here(time), |end| Ok(value(time, &end)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(value: Result<Value, Stop>) -> String {
        match value {
            Ok(Value::Time(long, short)) => format!("{long} {short}"),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn dates() {
        prepare();
        assert_eq!(show(of_pdf("D:20240102030405+01'30'")), "2024-01-02T03:04:05.000+01:30 2024-01-02T03:04:05+01:30");
        assert_eq!(show(of_pdf("D:20240702030405-00'00'")), "2024-07-02T03:04:05.000Z 2024-07-02T03:04:05Z");
        assert_eq!(show(of_c("Tue Jan  2 03:04:05 2024")), "2024-01-02T03:04:05.000 2024-01-02T03:04:05");
        for (text, is) in [
            ("2024-01-02T03:04:05", "2024-01-02T03:04:05.000 2024-01-02T03:04:05"), ("2024-01-02T03:04:05Z", "2024-01-02T03:04:05.000Z 2024-01-02T03:04:05Z"),
            ("2024-01-02T03:04:05.1+01:30", "2024-01-02T03:04:05.100+01:30 2024-01-02T03:04:05+01:30"), ("2024-01-02T03:04:05.123456789", "2024-01-02T03:04:05.123 2024-01-02T03:04:05"),
            ("2024-01-02T03:04:05.1236-0100", "2024-01-02T03:04:05.124-01:00 2024-01-02T03:04:05-01:00"), ("2024-01-02T03:04:05.000000000-00:00", "2024-01-02T03:04:05.000Z 2024-01-02T03:04:05Z"),
            ("2024", "2024-01-01T00:00:00.000Z 2024-01-01T00:00:00Z"), ("2024-02", "2024-02-01T00:00:00.000Z 2024-02-01T00:00:00Z"), ("03.02.2024", "2024-02-03T00:00:00.000Z 2024-02-03T00:00:00Z"),
            ("2024-02-03", "2024-02-03T00:00:00.000 2024-02-03T00:00:00"), ("2024-10-27T02:30:00", "2024-10-27T02:30:00.000 2024-10-27T02:30:00"),
        ] {
            assert_eq!(show(of_document(text)), is, "{text}");
        }
        for odd in ["", "x", "0000-01-01", "2024-02-30", "2024-03-31T02:30:00", "2024-01-02T24:00:00", "2024-01-02T03:04:60", "2024-01-02T03:04:05.1235", "2024-01-02T03:04:05.9996", "2024-01-02T03:04:05.", "2024-01-02T03:04:05+15:00", "2024-01-02T03:04", "2024-01-02 03:04:05", " 2024-01-02", "2024-1-2", "ä024", "2024-01-02T03:04:05+0é", "2024-01-02T03:04:05Zx", "2.1.2024"] {
            assert_eq!(of_document(odd).err(), Some(Stop::Theirs), "{odd}");
        }
        for odd in ["D:20240102030405Z", "D:20241302030405+01'30'", "D:20240331023000+01'00'", "D:2024010203040é+01'30'", "D:20240102030405+99'30'"] {
            assert_eq!(of_pdf(odd).err(), Some(Stop::Theirs), "{odd}");
        }
        for odd in ["", "today", "Tue Jan 32 03:04:05 2024", "Tue Jan 2 3:04:05 2024", "Tue Jan 2 03:04:05 2024 GMT", "Sun Mar 31 02:30:00 2024", "Di 2. Jan 03:04:05 2024"] {
            assert_eq!(of_c(odd).err(), Some(Stop::Theirs), "{odd}");
        }
    }
}
