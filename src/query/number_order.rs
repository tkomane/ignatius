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

#[cfg(test)]
mod tests;
