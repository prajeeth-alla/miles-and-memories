//! Accounts, and what the app and the backend say to each other about them.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::AccountId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("this is not an e-mail address")]
pub struct EmailError;

/// An e-mail address in lower case, so that one person has one account however
/// they type it. Only a message that arrives proves that it exists.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Email(String);

impl Email {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Email {
    type Err = EmailError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim().to_lowercase();
        let (local, host) = text.rsplit_once('@').ok_or(EmailError)?;
        let allowed =
            |c: char| !c.is_whitespace() && !c.is_control() && !matches!(c, '<' | '>' | ',' | ';' | '"' | '@');
        let valid = text.len() <= 254
            && (1..=64).contains(&local.len())
            && local.chars().all(allowed)
            && host.contains('.')
            && host.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_alphanumeric() || c == '-'));
        if valid { Ok(Self(text)) } else { Err(EmailError) }
    }
}

impl TryFrom<String> for Email {
    type Error = EmailError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<Email> for String {
    fn from(email: Email) -> Self {
        email.0
    }
}

impl fmt::Display for Email {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// `POST /v1/auth/codes`: send a code to this address.
#[derive(Debug, Serialize, Deserialize)]
pub struct CodeRequest {
    pub email: Email,
}

/// Its answer. The code works only with this, so nobody else can use up the
/// attempts at it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CodeSent {
    pub challenge: uuid::Uuid,
}

/// `POST /v1/auth/sessions`: sign in with the code.
#[derive(Debug, Serialize, Deserialize)]
pub struct SignIn {
    pub challenge: uuid::Uuid,
    pub code: String,
}

/// Its answer. Whoever has the token is signed in.
#[derive(Clone, Serialize, Deserialize)]
pub struct SignedIn {
    pub token: String,
    pub account: Account,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub email: Email,
}

/// Why the backend refused. The app has the words for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// The code is wrong, too old, used or tried too often.
    WrongCode,
    /// Too many codes for this address. Later it works again.
    TooManyCodes,
    /// The message couldn't be sent.
    MailFailed,
    /// Not signed in, or not any more.
    SignedOut,
    Failed,
}

/// The body of every answer that is an error.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Refused {
    pub refusal: Refusal,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_person_has_one_address_however_they_type_it() {
        assert_eq!(" Asha@Example.COM ".parse::<Email>().unwrap().as_str(), "asha@example.com");
        assert!("asha.k+trips@mail.example.co.in".parse::<Email>().is_ok());
    }

    #[test]
    fn what_could_change_a_message_is_refused() {
        let long = format!("{}@example.com", "a".repeat(65));
        for bad in [
            "",
            "asha",
            "@example.com",
            "asha@",
            "asha@localhost",
            "asha@example..com",
            "a b@example.com",
            "a@b@example.com",
            "asha@example.com\r\nBcc: all@example.com",
            "asha@example.com,ben@example.com",
            "Asha <asha@example.com>",
            &long,
        ] {
            assert_eq!(bad.parse::<Email>(), Err(EmailError), "{bad:?}");
        }
        assert!(serde_json::from_str::<CodeRequest>("{\"email\": \"nobody\"}").is_err());
    }
}
