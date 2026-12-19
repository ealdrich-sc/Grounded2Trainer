//! Text formatting helpers that reproduce the .NET output of the C# tool, so dumps from both can be diffed.

/// `Convert.ToHexString`: uppercase hex, no separators.
pub fn hex_upper(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02X}"));
    }
    s
}

/// `Probe.ParseHex`: hex with an optional `0x` / `0X` prefix (`Convert.ToUInt64(s, 16)`).
pub fn parse_hex(s: &str) -> Result<u64, String> {
    let digits = if s.len() >= 2 && s[..2].eq_ignore_ascii_case("0x") { &s[2..] } else { s };
    u64::from_str_radix(digits, 16).map_err(|_| format!("'{s}' is not a hex number."))
}

/// `int.Parse` for the optional decimal count arguments.
pub fn parse_count(s: &str) -> Result<usize, String> {
    s.parse::<usize>().map_err(|_| format!("'{s}' is not a count."))
}

/// C#'s `{v:X4}` for an `int`: at least four digits, negative values as 32-bit two's complement.
pub fn hex4(v: i32) -> String {
    format!("{:04X}", v as u32)
}

/// `double.ToString("R")` (.NET Core 3.0+, en-US): shortest round-trip digits, scientific notation
/// (`E+XX`) when the exponent is at least 15 or below -5.
pub fn f64_r(v: f64) -> String {
    round_trip(v.is_nan(), v.is_infinite(), v.is_sign_negative(), &format!("{:e}", v.abs()), 15)
}

/// `float.ToString("R")` (.NET Core 3.0+): as [`f64_r`] with the float precision (7) as threshold.
pub fn f32_r(v: f32) -> String {
    round_trip(v.is_nan(), v.is_infinite(), v.is_sign_negative(), &format!("{:e}", v.abs()), 7)
}

fn round_trip(nan: bool, inf: bool, negative: bool, sci: &str, precision: usize) -> String {
    if nan {
        return "NaN".into();
    }
    let sign = if negative { "-" } else { "" };
    if inf {
        return format!("{sign}\u{221E}");
    }
    // Rust's `{:e}` is the shortest round-trip form: "d.ddde<exp>".
    let (mantissa, exp) = sci.split_once('e').unwrap_or((sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.bytes().all(|b| b == b'0') {
        return format!("{sign}0");
    }
    let scale = exp + 1; // digits before the decimal point
    let max_digits = digits.len().max(precision) as i32;
    if scale > max_digits || scale < -3 {
        let rest = &digits[1..];
        let dot = if rest.is_empty() { String::new() } else { format!(".{rest}") };
        let esign = if exp < 0 { '-' } else { '+' };
        return format!("{sign}{}{dot}E{esign}{:02}", &digits[..1], exp.abs());
    }
    if scale <= 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-scale) as usize));
    }
    let scale = scale as usize;
    if digits.len() <= scale {
        format!("{sign}{digits}{}", "0".repeat(scale - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..scale], &digits[scale..])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_helpers() {
        assert_eq!(hex_upper(&[0x00, 0xAB, 0x5f]), "00AB5F");
        assert_eq!(hex_upper(&[]), "");
        assert_eq!(hex4(0x28), "0028");
        assert_eq!(hex4(0x12345), "12345");
        assert_eq!(hex4(-1), "FFFFFFFF");
    }

    #[test]
    fn parse_hex_accepts_prefix() {
        assert_eq!(parse_hex("0x1F"), Ok(0x1F));
        assert_eq!(parse_hex("0X1f"), Ok(0x1F));
        assert_eq!(parse_hex("7FF7A29A0000"), Ok(0x7FF7_A29A_0000));
        assert_eq!(parse_hex("40"), Ok(0x40));
        assert!(parse_hex("").is_err());
        assert!(parse_hex("0x").is_err());
        assert!(parse_hex("xyz").is_err());
        assert_eq!(parse_count("40"), Ok(40));
        assert!(parse_count("-1").is_err());
    }

    #[test]
    fn double_round_trip_like_dotnet() {
        assert_eq!(f64_r(0.0), "0");
        assert_eq!(f64_r(-0.0), "-0");
        assert_eq!(f64_r(1.0), "1");
        assert_eq!(f64_r(-2.5), "-2.5");
        assert_eq!(f64_r(0.1), "0.1");
        assert_eq!(f64_r(100.0), "100");
        assert_eq!(f64_r(123.456), "123.456");
        assert_eq!(f64_r(1e14), "100000000000000");
        assert_eq!(f64_r(1e15), "1E+15");
        assert_eq!(f64_r(1.5e300), "1.5E+300");
        assert_eq!(f64_r(0.0001), "0.0001");
        assert_eq!(f64_r(0.00001), "1E-05");
        assert_eq!(f64_r(1.2345e-7), "1.2345E-07");
        assert_eq!(f64_r(f64::NAN), "NaN");
        assert_eq!(f64_r(f64::INFINITY), "\u{221E}");
        assert_eq!(f64_r(f64::NEG_INFINITY), "-\u{221E}");
        assert_eq!(f64_r(1234567890123456789.0), "1.2345678901234568E+18");
    }

    #[test]
    fn float_round_trip_like_dotnet() {
        assert_eq!(f32_r(100.0), "100");
        assert_eq!(f32_r(0.1), "0.1");
        assert_eq!(f32_r(1234567.0), "1234567");
        assert_eq!(f32_r(1e7), "1E+07");
        assert_eq!(f32_r(16777216.0), "16777216");
        assert_eq!(f32_r(f32::MAX), "3.4028235E+38");
        assert_eq!(f32_r(-0.5), "-0.5");
    }
}
