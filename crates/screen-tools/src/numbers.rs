// SPDX-FileCopyrightText: 2026 The Saphirre OS authors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Numbers and words the way that Qt reads and writes them.

/// Enough digits to see whether something lies exactly in the middle. Qt rounds that up, Rust to the even one.
const ALL: usize = 60;

/// With two digits after the point
pub fn two_digits(number: f64) -> String {
    let all = format!("{:.ALL$}", number.abs());
    let (whole, rest) = all.split_once('.').unwrap_or((&all, "000"));
    let hundredths: u128 = format!("{whole}{}", &rest[..2]).parse().unwrap_or_default();
    let hundredths = hundredths + u128::from(rest.as_bytes()[2] >= b'5');
    format!("{}{}.{:02}", if number < 0. { "-" } else { "" }, hundredths / 100, hundredths % 100)
}

/// With as few digits as it takes to read the same number again. If two of those are just as near, the even one counts.
pub fn exact(number: f64) -> String {
    let text = number.to_string();
    let digits = text.split_once('.').map_or(0, |(_, rest)| rest.len());
    if digits == 0 { text } else { format!("{number:.digits$}") }
}

/// Six digits, like C's `%g`
pub fn short(number: f64) -> String {
    if number == 0. || !number.is_finite() {
        return if number == 0. { "0" } else if number.is_nan() { "nan" } else if number > 0. { "inf" } else { "-inf" }.into();
    }
    let all = format!("{:.ALL$e}", number.abs());
    let (digits, power) = all.split_once('e').unwrap_or((&all, "0"));
    let (digits, mut power) = (digits.replace('.', ""), power.parse::<i32>().unwrap_or_default());
    let mut six = digits[..6].parse::<u32>().unwrap_or_default() + u32::from(digits.as_bytes()[6] >= b'5');
    if six == 1_000_000 {
        (six, power) = (100_000, power + 1);
    }
    let digits = six.to_string();
    let sign = if number < 0. { "-" } else { "" };
    let point = |at: usize| format!("{}.{}", &digits[..at], &digits[at..]).trim_end_matches('0').trim_end_matches('.').to_owned();
    match usize::try_from(power) {
        Ok(power @ 0..6) => format!("{sign}{}", point(power + 1)),
        Err(_) if power >= -4 => format!("{sign}0.{}{}", "0".repeat((-power - 1).unsigned_abs() as usize), digits.trim_end_matches('0')),
        _ => format!("{sign}{}e{}{:02}", point(1), if power < 0 { "-" } else { "+" }, power.abs()),
    }
}

fn plain(text: &str) -> &str { text.trim_matches(|c: char| c.is_ascii_whitespace() || c == '\u{b}') }

pub fn whole(text: &str) -> Option<i32> { plain(text).parse().ok() }

pub fn unsigned(text: &str) -> Option<u32> { plain(text).parse().ok() }

/// Not `inf` and `nan`, which Qt takes for numbers, too
pub fn decimal(text: &str) -> Option<f64> { plain(text).parse().ok().filter(|n: &f64| n.is_finite() && !text.contains(['n', 'N'])) }

/// As remarks for developers show a text
pub fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\u{8}' => out += "\\b",
            '\u{c}' => out += "\\f",
            '\n' => out += "\\n",
            '\r' => out += "\\r",
            '\t' => out += "\\t",
            c if c.is_control() => out += &format!("\\u{:04X}", u32::from(c)),
            c => out.push(c),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_qt_writes_them() {
        for (number, text) in [
            (1., "1"), (1.25, "1.25"), (4. / 3., "1.33333"), (0., "0"), (0.005, "0.005"), (0.0001, "0.0001"), (0.00001, "1e-05"), (0.000_000_05, "5e-08"), (999_999.5, "1e+06"), (123_456., "123456"),
            (4_294_967_295., "4.29497e+09"), (1_234_565., "1.23457e+06"), (-12.5, "-12.5"), (100., "100"), (f64::INFINITY, "inf"),
        ] {
            assert_eq!(short(number), text);
        }
        for (number, text) in [(60., "60.00"), (59.951, "59.95"), (59.125, "59.13"), (59.375, "59.38"), (0.999, "1.00"), (0.001, "0.00"), (-1.5, "-1.50"), (143.999, "144.00")] {
            assert_eq!(two_digits(number), text);
        }
    }

    #[test]
    fn as_few_digits_as_possible() {
        for (number, text) in [(f64::from(83.819_f32), "83.81900024414062"), (f64::from(59.951_f32), "59.95100021362305"), (60., "60"), (0.1, "0.1"), (1.25, "1.25"), (4. / 3., "1.3333333333333333"), (0.0001, "0.0001")] {
            assert_eq!(exact(number), text);
            assert_eq!(text.parse(), Ok(number));
        }
    }

    #[test]
    fn as_qt_reads_them() {
        assert_eq!([whole("5"), whole("-3"), whole("+7"), whole(""), whole("5x"), whole("0x5"), whole("99999999999")], [Some(5), Some(-3), Some(7), None, None, None, None]);
        assert_eq!([unsigned("5"), unsigned("-3"), unsigned("4294967295")], [Some(5), None, Some(u32::MAX)]);
        assert_eq!([decimal("1.5"), decimal("1."), decimal(".5"), decimal("2e0"), decimal(""), decimal("1.5.2"), decimal("nan"), decimal("inf"), decimal("1e999")], [Some(1.5), Some(1.), Some(0.5), Some(2.), None, None, None, None, None]);
    }

    #[test]
    fn quotes() { assert_eq!(quoted("a \"b\"\\\n\u{1}ü"), "\"a \\\"b\\\"\\\\\\n\\u0001ü\""); }
}
