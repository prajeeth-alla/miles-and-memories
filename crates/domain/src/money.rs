use std::fmt;
use std::str::FromStr;

use mm_expense_engine::{MAX_AMOUNT, Minor};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum MoneyError {
    #[error("a currency is three letters, such as INR")]
    Currency,
    #[error("this is not an amount of money")]
    Amount,
}

/// An ISO 4217 currency.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Currency([u8; 3]);

impl Currency {
    #[must_use]
    pub fn code(&self) -> &str {
        // Only ASCII letters get in.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// Digits after the decimal point: paise have two, yen none.
    #[must_use]
    pub fn decimals(self) -> u32 {
        match self.code() {
            "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX" | "VND" | "VUV"
            | "XAF" | "XOF" | "XPF" => 0,
            "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
            _ => 2,
        }
    }

    /// Reads what a person typed, such as `1,250.5` or `1.250,50`, without
    /// going through a float. The last separator is the decimal point if so
    /// many digits as the currency allows follow it.
    pub fn parse_amount(self, text: &str) -> Result<Minor, MoneyError> {
        let text: String = text.chars().filter(|c| !c.is_whitespace() && *c != '\'').collect();
        let decimals = self.decimals() as usize;
        let split = text.rfind(['.', ',']).filter(|at| {
            let digits = text.len() - at - 1;
            // `1,250` is a thousand in any currency with two decimals or none.
            decimals > 0 && digits <= decimals
        });
        let (whole, fraction) = split.map_or((text.as_str(), ""), |at| (&text[..at], &text[at + 1..]));
        let whole: String = whole.chars().filter(|c| !matches!(c, '.' | ',')).collect();
        if whole.is_empty() && fraction.is_empty() {
            return Err(MoneyError::Amount);
        }
        let digits = format!("{whole}{fraction:0<decimals$}");
        if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(MoneyError::Amount);
        }
        digits.parse().ok().filter(|amount| *amount <= MAX_AMOUNT).ok_or(MoneyError::Amount)
    }

    /// The plain number, such as `1250.50`, for an input field.
    #[must_use]
    pub fn plain(self, amount: Minor) -> String {
        let sign = if amount < 0 { "-" } else { "" };
        let unit = 10_u64.pow(self.decimals());
        let (whole, rest) = (amount.unsigned_abs() / unit, amount.unsigned_abs() % unit);
        match self.decimals() as usize {
            0 => format!("{sign}{whole}"),
            decimals => format!("{sign}{whole}.{rest:0decimals$}"),
        }
    }

    /// The number to read: `1,250.50`, and `1,00,000.00` where people count
    /// in lakhs.
    #[must_use]
    pub fn grouped(self, amount: Minor) -> String {
        let plain = self.plain(amount);
        let start = usize::from(amount < 0);
        let end = plain.find('.').unwrap_or(plain.len());
        let lakhs = matches!(self.code(), "INR" | "PKR" | "BDT" | "NPR" | "LKR" | "BTN");
        let mut text = String::with_capacity(plain.len() + 6);
        for (at, digit) in plain.char_indices() {
            if at > start && at < end {
                let left = end - at;
                if left == 3 || left > 3 && (left - 3).is_multiple_of(if lakhs { 2 } else { 3 }) {
                    text.push(',');
                }
            }
            text.push(digit);
        }
        text
    }
}

impl FromStr for Currency {
    type Err = MoneyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let code: [u8; 3] = text.as_bytes().try_into().map_err(|_| MoneyError::Currency)?;
        if code.iter().all(u8::is_ascii_alphabetic) {
            Ok(Self(code.map(|letter| letter.to_ascii_uppercase())))
        } else {
            Err(MoneyError::Currency)
        }
    }
}

impl TryFrom<String> for Currency {
    type Error = MoneyError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Currency> for String {
    fn from(currency: Currency) -> Self {
        currency.code().to_owned()
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_are_read_as_people_write_them() {
        let read = |currency: &str, text| currency.parse::<Currency>().unwrap().parse_amount(text);
        for (text, amount) in [
            ("1250", 125_000),
            ("1,250", 125_000),
            ("1,250.5", 125_050),
            ("1.250,50", 125_050),
            (" 12 500.00", 1_250_000),
            (".5", 50),
            ("7.", 700),
        ] {
            assert_eq!(read("INR", text), Ok(amount), "{text}");
        }
        assert_eq!(read("JPY", "1,250"), Ok(1_250));
        assert_eq!(read("KWD", "1.250"), Ok(1_250));
        for text in ["", ".", "-5", "five", "1e5", "99999999999999999999"] {
            assert_eq!(read("INR", text), Err(MoneyError::Amount), "{text}");
        }
    }

    #[test]
    fn amounts_are_written_with_the_currencys_decimals() {
        let plain = |currency: &str, amount| currency.parse::<Currency>().unwrap().plain(amount);
        assert_eq!(plain("inr", 125_005), "1250.05");
        assert_eq!(plain("INR", -5), "-0.05");
        assert_eq!(plain("JPY", 1_250), "1250");
        assert_eq!(plain("KWD", 1), "0.001");
    }

    #[test]
    fn long_amounts_are_grouped_as_people_read_them() {
        let grouped = |currency: &str, amount| currency.parse::<Currency>().unwrap().grouped(amount);
        assert_eq!(grouped("INR", 99_900), "999.00");
        assert_eq!(grouped("INR", 5_000_000), "50,000.00");
        assert_eq!(grouped("INR", 1_234_567_890), "1,23,45,678.90");
        assert_eq!(grouped("INR", -10_000_000), "-1,00,000.00");
        assert_eq!(grouped("USD", 123_456_789), "1,234,567.89");
        assert_eq!(grouped("USD", -100_000), "-1,000.00");
        assert_eq!(grouped("JPY", 1_250_000), "1,250,000");
        assert_eq!(grouped("JPY", 0), "0");
    }

    #[test]
    fn a_currency_is_three_letters_also_in_json() {
        assert!("RUPEE".parse::<Currency>().is_err());
        assert!("₹".parse::<Currency>().is_err());
        assert!(serde_json::from_str::<Currency>("\"I1R\"").is_err());
        assert_eq!(serde_json::to_string(&"eur".parse::<Currency>().unwrap()).unwrap(), "\"EUR\"");
    }
}
