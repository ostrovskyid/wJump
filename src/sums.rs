//! Sums and units, typed into the launcher or the palette: `12*1.2`, `15% of 80`, `10 km in miles`. No Windows code.

/// Longer texts are no sums. It also keeps brackets from going too deep.
const LONGEST: usize = 80;

/// The result as text. None if this is no sum, also for a number alone.
pub fn answer(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches('=').trim().to_lowercase();
    if text.is_empty() || text.len() > LONGEST || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    convert(&text).or_else(|| {
        let mut sum = Sum { rest: text.trim(), steps: 0 };
        let result = sum.all()?;
        (sum.rest.is_empty() && sum.steps > 0).then(|| show(result))?
    })
}

fn show(n: f64) -> Option<String> {
    if !n.is_finite() {
        return None;
    }
    // Ten digits that count hide what goes wrong in the last ones, as in 0.1 + 0.2.
    let size = if n == 0.0 { 0 } else { n.abs().log10().floor() as i32 };
    if !(-9..15).contains(&size) {
        return Some(format!("{n:e}"));
    }
    let text = format!("{n:.*}", (9 - size).clamp(0, 15) as usize);
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    Some(if text == "-0" { "0" } else { text }.into())
}

struct Sum<'a> {
    rest: &'a str,
    /// How much there was to do.
    steps: usize,
}

impl Sum<'_> {
    fn take(&mut self, sign: &str) -> bool {
        let rest = self.rest.trim_start().strip_prefix(sign);
        self.rest = rest.unwrap_or(self.rest);
        self.steps += rest.is_some() as usize;
        rest.is_some()
    }

    fn all(&mut self) -> Option<f64> {
        let mut result = self.product()?;
        loop {
            let plus = self.take("+");
            if !plus && !self.take("-") {
                self.rest = self.rest.trim_start();
                return Some(result);
            }
            let next = self.product()?;
            result += if plus { next } else { -next };
        }
    }

    fn product(&mut self) -> Option<f64> {
        let mut result = self.signed()?;
        loop {
            if self.take("*") || self.take("\u{D7}") || self.take("of ") || self.take("x ") {
                result *= self.signed()?;
            } else if self.take("/") || self.take("\u{F7}") {
                result /= self.signed()?;
            } else {
                return Some(result);
            }
        }
    }

    fn signed(&mut self) -> Option<f64> {
        if self.take("-") {
            self.steps -= 1; // a number alone is no sum, with a minus neither
            return Some(-self.signed()?);
        }
        let mut result = self.one()?;
        while self.take("%") {
            result /= 100.0;
        }
        // From right to left, and stronger than a minus before it.
        if self.take("^") { Some(result.powf(self.signed()?)) } else { Some(result) }
    }

    fn one(&mut self) -> Option<f64> {
        if self.take("(") {
            let result = self.all()?;
            return self.take(")").then_some(result);
        }
        let (number, rest) = number(self.rest.trim_start())?;
        self.rest = rest;
        Some(number)
    }
}

/// A number at the beginning, and what follows. A comma before three digits only makes a large number easier to read.
fn number(text: &str) -> Option<(f64, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(text.len());
    let digits = &text[..end];
    let mut parts = digits.split(',');
    let first = parts.next().unwrap_or("");
    let whole = |p: &str| p.split('.').next().unwrap_or("").len() == 3;
    let plain = if digits.contains(',') && !first.is_empty() && first.len() <= 3 && !first.starts_with('0') && parts.all(whole) {
        digits.replace(',', "")
    } else {
        digits.replace(',', ".")
    };
    Some((plain.parse().ok()?, &text[end..]))
}

/// Names, and what one of it is in the first of its kind.
type Units = &'static [(&'static [&'static str], f64)];
const UNITS: &[Units] = &[
    &[(&["m", "meter", "meters", "metre", "metres"], 1.0), (&["km", "kilometers", "kilometres"], 1000.0), (&["cm"], 0.01), (&["mm"], 0.001),
        (&["mi", "mile", "miles"], 1609.344), (&["yd", "yard", "yards"], 0.9144), (&["ft", "foot", "feet"], 0.3048), (&["in", "inch", "inches"], 0.0254)],
    &[(&["kg", "kilo", "kilos"], 1.0), (&["g", "gram", "grams"], 0.001), (&["mg"], 1e-6), (&["t", "ton", "tons"], 1000.0),
        (&["lb", "lbs", "pound", "pounds"], 0.45359237), (&["oz", "ounce", "ounces"], 0.028349523125)],
    &[(&["l", "liter", "liters", "litre", "litres"], 1.0), (&["ml"], 0.001), (&["gal", "gallon", "gallons"], 3.785411784), (&["cup", "cups"], 0.2365882365),
        (&["floz"], 0.0295735295625)],
    &[(&["km/h", "kmh", "kph"], 1.0), (&["mph"], 1.609344), (&["m/s"], 3.6), (&["knot", "knots", "kn"], 1.852)],
    &[(&["b", "byte", "bytes"], 1.0), (&["kb"], 1e3), (&["mb"], 1e6), (&["gb"], 1e9), (&["tb"], 1e12), (&["kib"], 1024.0), (&["mib"], 1048576.0),
        (&["gib"], 1073741824.0), (&["tib"], 1099511627776.0)],
    &[(&["s", "sec", "second", "seconds"], 1.0), (&["min", "minute", "minutes"], 60.0), (&["h", "hour", "hours"], 3600.0), (&["d", "day", "days"], 86400.0),
        (&["week", "weeks"], 604800.0)],
];

fn convert(text: &str) -> Option<String> {
    let (n, rest) = match text.strip_prefix('-') {
        Some(t) => number(t).map(|(n, rest)| (-n, rest))?,
        None => number(text)?,
    };
    let mut words = rest.split_whitespace();
    let (from, middle, to) = (words.next()?, words.next()?, words.next()?);
    if !matches!(middle, "in" | "to") || words.next().is_some() {
        return None;
    }
    let result = degrees(n, from, to).or_else(|| {
        UNITS.iter().find_map(|kind| {
            let size = |name: &str| kind.iter().find(|u| u.0.contains(&name)).map(|u| u.1);
            Some(n * size(from)? / size(to)?)
        })
    })?;
    Some(format!("{} {to}", show(result)?))
}

fn degrees(n: f64, from: &str, to: &str) -> Option<f64> {
    let kind = |name: &str| match name.trim_start_matches('\u{B0}') {
        "c" | "celsius" => Some('c'),
        "f" | "fahrenheit" => Some('f'),
        "k" | "kelvin" => Some('k'),
        _ => None,
    };
    let celsius = match kind(from)? {
        'f' => (n - 32.0) / 1.8,
        'k' => n - 273.15,
        _ => n,
    };
    Some(match kind(to)? {
        'f' => celsius * 1.8 + 32.0,
        'k' => celsius + 273.15,
        _ => celsius,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all<const N: usize>(texts: [&str; N]) -> [String; N] {
        texts.map(|t| answer(t).unwrap_or_else(|| "-".into()))
    }

    #[test]
    fn sums_are_worked_out_in_the_usual_order() {
        assert_eq!(all(["2+3*4", "(2+3) * 4", "2^3^2", "-2^2", "10/4=", "7 - -2"]), ["14", "20", "512", "-4", "2.5", "9"]);
        assert_eq!(all(["0.1+0.2", "1/3", "1e", "10/0", "2*3 x 4"]), ["0.3", "0.3333333333", "-", "-", "24"]);
        assert_eq!(all(["15% of 80", "80*15%", "1,5*2", "1,500*2", "1,234,567.5+0", "0,125*8"]), ["12", "12", "3", "3000", "1234567.5", "1"]);
        assert_eq!(all(["9^99", "1000000*1000000", "5-5", "1/4096"]), [&format!("{:e}", 9f64.powf(99.0)), "1000000000000", "0", "0.000244140625"]);
    }

    #[test]
    fn names_and_numbers_alone_are_no_sums() {
        assert_eq!(all(["7", "-7", "7-zip", "c++", "2+", "(2", "2)", "word 2", "", "+", "50%x"]), ["-"; 11]);
        assert_eq!(answer(&"(".repeat(5000)), None);
        assert_eq!(answer(&format!("1{}", "+1".repeat(5000))), None);
    }

    #[test]
    fn units_are_converted_within_their_kind() {
        assert_eq!(all(["10 km in miles", "10km to mi", "5 in to cm", "100 mph in km/h"]), ["6.213711922 miles", "6.213711922 mi", "12.7 cm", "160.9344 km/h"]);
        assert_eq!(all(["20 c in f", "-40 f to c", "0 c to k", "1 gib in mb", "90 min in h"]), ["68 f", "-40 c", "273.15 k", "1073.741824 mb", "1.5 h"]);
        assert_eq!(all(["10 km in kg", "10 km", "10 in in", "10 km in miles please"]), ["-"; 4]);
    }
}
