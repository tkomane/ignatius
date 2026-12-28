//! The order that PostgreSQL gives to the text of its numbers.

use std::cmp::Ordering;

/// A number as the server writes it, in the order of `numeric` and `float8`.
///
/// The order of the variants is that of PostgreSQL: `NaN` is above `Infinity`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NumberKey {
    /// `-Infinity`.
    NegativeInfinity,
    /// Any other number, compared digit by digit and never rounded.
    Finite(DecimalKey),
    /// `Infinity`.
    Infinity,
    /// `NaN`.
    NaN,
}

impl NumberKey {
    /// Reads a value of a numeric column.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        match input.trim() {
            "-Infinity" => Some(Self::NegativeInfinity),
            "Infinity" => Some(Self::Infinity),
            "NaN" => Some(Self::NaN),
            finite => Self::parse_finite(finite),
        }
    }

    /// Reads a number, but not `Infinity` or `NaN`, which may be plain words in
    /// a column of another type.
    pub(crate) fn parse_finite(input: &str) -> Option<Self> {
        DecimalKey::parse(input).map(Self::Finite)
    }
}

/// A decimal spelling represented without floating-point conversion.
#[derive(Debug, Clone)]
pub(crate) struct DecimalKey {
    negative: bool,
    digits: String,
    scale: i64,
}

impl DecimalKey {
    fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        if input.is_empty() {
            return None;
        }

        let (mantissa, exponent) = match input.find(['e', 'E']) {
            Some(index) => {
                if input[index + 1..].contains(['e', 'E']) {
                    return None;
                }
                let exponent = input[index + 1..].parse::<i64>().ok()?;
                (&input[..index], exponent)
            }
            None => (input, 0),
        };

        let (negative, mantissa) = match mantissa.as_bytes().first().copied() {
            Some(b'-') => (true, &mantissa[1..]),
            Some(b'+') => (false, &mantissa[1..]),
            _ => (false, mantissa),
        };
        if mantissa.is_empty() {
            return None;
        }

        let mut seen_dot = false;
        let mut digits = String::new();
        let mut fraction = 0i64;
        let mut has_digit = false;
        for byte in mantissa.bytes() {
            match byte {
                b'0'..=b'9' => {
                    has_digit = true;
                    digits.push(char::from(byte));
                    if seen_dot {
                        fraction = fraction.checked_add(1)?;
                    }
                }
                b'.' if !seen_dot => seen_dot = true,
                _ => return None,
            }
        }
        if !has_digit {
            return None;
        }

        let first_nonzero = digits
            .bytes()
            .position(|byte| byte != b'0')
            .unwrap_or(digits.len());
        if first_nonzero == digits.len() {
            return Some(Self {
                negative: false,
                digits: "0".to_owned(),
                scale: 0,
            });
        }
        if first_nonzero > 0 {
            digits.drain(..first_nonzero);
        }

        let mut scale = fraction.checked_sub(exponent)?;
        while digits.len() > 1 && digits.ends_with('0') {
            let Some(next_scale) = scale.checked_sub(1) else {
                break;
            };
            digits.pop();
            scale = next_scale;
        }

        Some(Self {
            negative,
            digits,
            scale,
        })
    }

    fn is_zero(&self) -> bool {
        self.digits == "0"
    }

    fn magnitude_cmp(&self, other: &Self) -> Ordering {
        // Zero is written with one digit, which would rank it above 0.5.
        match (self.is_zero(), other.is_zero()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            (false, false) => {}
        }
        let self_places = (self.digits.len() as i64).saturating_sub(self.scale);
        let other_places = (other.digits.len() as i64).saturating_sub(other.scale);
        self_places.cmp(&other_places).then_with(|| {
            let length = self.digits.len().max(other.digits.len());
            for index in 0..length {
                let left = self.digits.as_bytes().get(index).copied().unwrap_or(b'0');
                let right = other.digits.as_bytes().get(index).copied().unwrap_or(b'0');
                match left.cmp(&right) {
                    Ordering::Equal => {}
                    difference => return difference,
                }
            }
            Ordering::Equal
        })
    }
}

impl PartialEq for DecimalKey {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for DecimalKey {}

impl Ord for DecimalKey {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => self.magnitude_cmp(other),
            (true, true) => self.magnitude_cmp(other).reverse(),
        }
    }
}

impl PartialOrd for DecimalKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// A PostgreSQL `money` value as written under `lc_monetary`.
///
/// Only unambiguous currency-marked amounts are parsed. Amounts carrying
/// different currency symbols sort by symbol first so no exchange rate is ever
/// invented; callers computing a single min/max should require one shared
/// [`MoneyKey::currency`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct MoneyKey {
    currency: String,
    amount: DecimalKey,
}

impl MoneyKey {
    /// Returns the currency symbol parsed from the value.
    pub(crate) fn currency(&self) -> &str {
        &self.currency
    }

    /// Reads a PostgreSQL `money` string conservatively.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }

        let (negative, currency, number_part) = if let Some(inner) = trimmed
            .strip_prefix('(')
            .and_then(|rest| rest.strip_suffix(')'))
        {
            let (currency, body) = take_currency_symbol(inner.trim())?;
            (true, currency, body)
        } else {
            let (lead_sign, after_sign) = take_optional_sign(trimmed);
            let (currency, after_currency) = take_currency_symbol(after_sign)?;
            if let Some(neg) = lead_sign {
                (neg, currency, after_currency)
            } else if let Some(inner) = after_currency
                .strip_prefix('(')
                .and_then(|rest| rest.strip_suffix(')'))
            {
                (true, currency, inner.trim())
            } else {
                let (inner_sign, body) = take_optional_sign(after_currency);
                (inner_sign.unwrap_or(false), currency, body)
            }
        };

        let normalized = parse_money_magnitude(number_part)?;
        let signed = if negative {
            format!("-{normalized}")
        } else {
            normalized
        };
        let amount = DecimalKey::parse(&signed)?;
        Some(Self { currency, amount })
    }
}

fn is_currency_symbol(ch: char) -> bool {
    matches!(
        ch,
        '$' | '€'
            | '£'
            | '¥'
            | '₹'
            | '₩'
            | '₽'
            | '₺'
            | '₴'
            | '₫'
            | '₱'
            | '₦'
            | '฿'
            | '₪'
            | '₡'
            | '₸'
            | '₼'
            | '₾'
            | '¢'
            | '¤'
    )
}

fn take_optional_sign(text: &str) -> (Option<bool>, &str) {
    if let Some(rest) = text.strip_prefix('-') {
        (Some(true), rest.trim_start_matches(is_money_space))
    } else if let Some(rest) = text.strip_prefix('+') {
        (Some(false), rest.trim_start_matches(is_money_space))
    } else {
        (None, text)
    }
}

fn take_currency_symbol(text: &str) -> Option<(String, &str)> {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let first = chars.next()?;
    if is_currency_symbol(first) {
        let rest = chars.as_str().trim_start_matches(is_money_space);
        if rest.is_empty() {
            return None;
        }
        return Some((first.to_string(), rest));
    }
    let last = trimmed.chars().next_back()?;
    if is_currency_symbol(last) {
        let end = trimmed.len() - last.len_utf8();
        let rest = trimmed[..end].trim_end_matches(is_money_space);
        if rest.is_empty() {
            return None;
        }
        return Some((last.to_string(), rest));
    }
    None
}

fn is_money_space(ch: char) -> bool {
    matches!(ch, ' ' | '\u{00a0}' | '\u{202f}')
}

fn is_strict_thousands(int_part: &str, sep: char) -> bool {
    let mut groups = int_part.split(sep);
    let Some(first) = groups.next() else {
        return false;
    };
    if !(1..=3).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    groups.all(|group| group.len() == 3 && group.bytes().all(|b| b.is_ascii_digit()))
}

fn parse_money_magnitude(raw: &str) -> Option<String> {
    let text = raw.trim_matches(is_money_space);
    if text.is_empty() {
        return None;
    }
    if !text
        .chars()
        .all(|ch| ch.is_ascii_digit() || ch == '.' || ch == ',' || is_money_space(ch))
    {
        return None;
    }

    let dot_count = text.bytes().filter(|&b| b == b'.').count();
    let comma_count = text.bytes().filter(|&b| b == b',').count();
    let has_space = text.chars().any(is_money_space);

    let (int_raw, frac_raw, thousands_sep) = match (dot_count > 0, comma_count > 0) {
        (true, true) => {
            if has_space {
                return None;
            }
            let last_dot = text.rfind('.').unwrap_or(0);
            let last_comma = text.rfind(',').unwrap_or(0);
            let (dec_idx, dec_sep, thou_sep) = if last_dot > last_comma {
                (last_dot, '.', ',')
            } else {
                (last_comma, ',', '.')
            };
            let (int_part, rest) = text.split_at(dec_idx);
            let frac_part = &rest[dec_sep.len_utf8()..];
            if frac_part.is_empty() || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            if int_part.contains(dec_sep) {
                return None;
            }
            (int_part, Some(frac_part), Some(thou_sep))
        }
        (true, false) => {
            if dot_count == 1 {
                let (int_part, frac_part) = text.split_once('.')?;
                (int_part, Some(frac_part), has_space.then_some(' '))
            } else if has_space {
                return None;
            } else {
                (text, None, Some('.'))
            }
        }
        (false, true) => {
            if comma_count == 1 {
                let (int_part, after) = text.split_once(',')?;
                if !has_space
                    && after.len() == 3
                    && (1..=3).contains(&int_part.len())
                    && !int_part.starts_with('0')
                    && after.bytes().all(|b| b.is_ascii_digit())
                    && int_part.bytes().all(|b| b.is_ascii_digit())
                {
                    (text, None, Some(','))
                } else {
                    (int_part, Some(after), has_space.then_some(' '))
                }
            } else if has_space {
                return None;
            } else {
                (text, None, Some(','))
            }
        }
        (false, false) => (text, None, has_space.then_some(' ')),
    };

    let int_digits = if let Some(sep) = thousands_sep {
        if sep == ' ' {
            let normalized: String = int_raw
                .chars()
                .map(|ch| if is_money_space(ch) { ' ' } else { ch })
                .collect();
            if !is_strict_thousands(&normalized, ' ') {
                return None;
            }
            normalized.replace(' ', "")
        } else {
            if !is_strict_thousands(int_raw, sep) {
                return None;
            }
            int_raw.replace(sep, "")
        }
    } else {
        if !int_raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        int_raw.to_owned()
    };

    let frac_digits = match frac_raw {
        Some(frac) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some(frac)
        }
        None => None,
    };

    match frac_digits {
        Some(frac) if !int_digits.is_empty() => Some(format!("{int_digits}.{frac}")),
        Some(frac) => Some(format!("0.{frac}")),
        None if !int_digits.is_empty() => Some(int_digits),
        None => None,
    }
}

const NANOS_PER_SECOND: i128 = 1_000_000_000;
const NANOS_PER_MINUTE: i128 = 60 * NANOS_PER_SECOND;
const NANOS_PER_HOUR: i128 = 60 * NANOS_PER_MINUTE;
const NANOS_PER_DAY: i128 = 24 * NANOS_PER_HOUR;

/// A PostgreSQL `interval` value compared using the server's canonical formula:
/// `1 year = 12 months`, `1 month = 30 days`, and `1 day = 24 hours`.
///
/// Accepts PostgreSQL default `postgres` style (e.g. `1 year 2 mons 3 days 04:05:06.789`)
/// and ISO 8601 duration style (e.g. `P1Y2M3DT4H5M6.789S`). Sub-nanosecond precision
/// or malformed inputs are refused rather than rounded or guessed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct IntervalKey {
    total_nanos: i128,
}

impl IntervalKey {
    /// Reads a PostgreSQL `interval` string.
    pub(crate) fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return None;
        }
        let total_nanos =
            parse_iso8601_interval(trimmed).or_else(|| parse_postgres_interval(trimmed))?;
        Some(Self { total_nanos })
    }
}

fn parse_postgres_interval(input: &str) -> Option<i128> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }

    let mut months: i128 = 0;
    let mut days: i128 = 0;
    let mut time_nanos: i128 = 0;
    let mut seen_year = false;
    let mut seen_mon = false;
    let mut seen_day = false;
    let mut seen_time = false;

    let mut index = 0;
    while index < tokens.len() {
        let token = tokens[index];
        if token.contains(':') {
            if seen_time {
                return None;
            }
            time_nanos = parse_clock_time_nanos(token)?;
            seen_time = true;
            index += 1;
            continue;
        }
        let value = token.parse::<i128>().ok()?;
        let unit = tokens.get(index + 1)?.to_ascii_lowercase();
        match unit.as_str() {
            "year" | "years" | "yr" | "yrs" | "y" if !seen_year => {
                months = months.checked_add(value.checked_mul(12)?)?;
                seen_year = true;
            }
            "mon" | "mons" | "month" | "months" if !seen_mon => {
                months = months.checked_add(value)?;
                seen_mon = true;
            }
            "day" | "days" | "d" if !seen_day => {
                days = days.checked_add(value)?;
                seen_day = true;
            }
            _ => return None,
        }
        index += 2;
    }

    let total_days = months.checked_mul(30)?.checked_add(days)?;
    total_days
        .checked_mul(NANOS_PER_DAY)?
        .checked_add(time_nanos)
}

fn parse_clock_time_nanos(token: &str) -> Option<i128> {
    let (negative, rest) = if let Some(stripped) = token.strip_prefix('-') {
        (true, stripped)
    } else if let Some(stripped) = token.strip_prefix('+') {
        (false, stripped)
    } else {
        (false, token)
    };
    let mut parts = rest.split(':');
    let hours_str = parts.next()?;
    let mins_str = parts.next()?;
    let secs_str = parts.next();
    if parts.next().is_some() {
        return None;
    }
    if hours_str.is_empty() || !hours_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if mins_str.len() != 2 || !mins_str.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours = hours_str.parse::<i128>().ok()?;
    let mins = mins_str.parse::<i128>().ok()?;
    if mins >= 60 {
        return None;
    }
    let secs_nanos = match secs_str {
        Some(secs_part) => {
            let (int_str, frac_str) = match secs_part.split_once('.') {
                Some((i, f)) => (i, Some(f)),
                None => (secs_part, None),
            };
            if int_str.len() != 2 || !int_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let secs = int_str.parse::<i128>().ok()?;
            if secs >= 60 {
                return None;
            }
            let frac_nanos = parse_fractional_nanos(frac_str)?;
            secs.checked_mul(NANOS_PER_SECOND)?
                .checked_add(frac_nanos)?
        }
        None => 0,
    };

    let mag = hours
        .checked_mul(NANOS_PER_HOUR)?
        .checked_add(mins.checked_mul(NANOS_PER_MINUTE)?)?
        .checked_add(secs_nanos)?;
    if negative {
        mag.checked_neg()
    } else {
        Some(mag)
    }
}

fn parse_fractional_nanos(frac: Option<&str>) -> Option<i128> {
    let Some(frac) = frac else {
        return Some(0);
    };
    if frac.is_empty() || frac.len() > 9 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let scaled = frac.parse::<i128>().ok()?;
    let factor = 10i128.pow((9 - frac.len()) as u32);
    scaled.checked_mul(factor)
}

fn parse_iso8601_interval(input: &str) -> Option<i128> {
    let (overall_neg, after_sign) = if let Some(rest) = input.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = input.strip_prefix('+') {
        (false, rest)
    } else {
        (false, input)
    };
    let rest = after_sign.strip_prefix('P')?;
    if rest.is_empty() {
        return None;
    }

    let mut months: i128 = 0;
    let mut days: i128 = 0;
    let mut time_nanos: i128 = 0;
    let mut in_time = false;
    let mut seen_any = false;
    let mut seen_time_after_t = false;
    let mut cursor = rest;

    while !cursor.is_empty() {
        if let Some(after_t) = cursor.strip_prefix('T') {
            if in_time || after_t.is_empty() {
                return None;
            }
            in_time = true;
            cursor = after_t;
            continue;
        }
        let unit_idx = cursor.find(|ch: char| ch.is_ascii_alphabetic())?;
        let (num_str, tail) = cursor.split_at(unit_idx);
        let unit = tail.as_bytes().first().copied()?;
        cursor = &tail[1..];
        if num_str.is_empty() {
            return None;
        }

        if unit == b'S' && in_time {
            let (neg, unsigned) = if let Some(s) = num_str.strip_prefix('-') {
                (true, s)
            } else if let Some(s) = num_str.strip_prefix('+') {
                (false, s)
            } else {
                (false, num_str)
            };
            let (int_str, frac_str) = match unsigned.split_once('.') {
                Some((i, f)) => (i, Some(f)),
                None => (unsigned, None),
            };
            if int_str.is_empty() || !int_str.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let secs = int_str.parse::<i128>().ok()?;
            let frac = parse_fractional_nanos(frac_str)?;
            let mut val = secs.checked_mul(NANOS_PER_SECOND)?.checked_add(frac)?;
            if neg {
                val = val.checked_neg()?;
            }
            time_nanos = time_nanos.checked_add(val)?;
            seen_time_after_t = true;
            seen_any = true;
            continue;
        }

        let value = num_str.parse::<i128>().ok()?;
        match (in_time, unit) {
            (false, b'Y') => months = months.checked_add(value.checked_mul(12)?)?,
            (false, b'M') => months = months.checked_add(value)?,
            (false, b'W') => days = days.checked_add(value.checked_mul(7)?)?,
            (false, b'D') => days = days.checked_add(value)?,
            (true, b'H') => {
                time_nanos = time_nanos.checked_add(value.checked_mul(NANOS_PER_HOUR)?)?;
                seen_time_after_t = true;
            }
            (true, b'M') => {
                time_nanos = time_nanos.checked_add(value.checked_mul(NANOS_PER_MINUTE)?)?;
                seen_time_after_t = true;
            }
            _ => return None,
        }
        seen_any = true;
    }

    if !seen_any || (in_time && !seen_time_after_t) {
        return None;
    }
    let total_days = months.checked_mul(30)?.checked_add(days)?;
    let total = total_days
        .checked_mul(NANOS_PER_DAY)?
        .checked_add(time_nanos)?;
    if overall_neg {
        total.checked_neg()
    } else {
        Some(total)
    }
}

#[cfg(test)]
mod tests;
