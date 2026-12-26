//! Sends the few messages that the backend has to send.

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use mm_domain::Email;

type Failure = Box<dyn std::error::Error + Send + Sync>;

#[allow(clippy::large_enum_variant, reason = "there is one")]
pub enum Mailer {
    Smtp {
        transport: AsyncSmtpTransport<Tokio1Executor>,
        from: Mailbox,
    },
    /// For development: writes the message to the log instead of sending it.
    Log,
    /// For tests: keeps the messages.
    Memory(std::sync::Mutex<Vec<(Email, String)>>),
}

impl Mailer {
    /// `log`, or the address of an SMTP server such as
    /// `smtps://user:password@mail.example.com`.
    pub fn new(server: &str, from: Option<&str>) -> Result<Self, Failure> {
        if server == "log" {
            return Ok(Self::Log);
        }
        let encrypted = server.starts_with("smtps://") || server.contains("tls=required");
        if !encrypted {
            return Err("MM_MAIL has to encrypt: smtps://…, or smtp://…?tls=required".into());
        }
        Ok(Self::Smtp {
            transport: AsyncSmtpTransport::<Tokio1Executor>::from_url(server)?
                .timeout(Some(std::time::Duration::from_secs(10)))
                .build(),
            from: from.ok_or("MM_MAIL_FROM is missing")?.parse()?,
        })
    }

    pub async fn send_code(&self, to: &Email, code: &str) -> Result<(), Failure> {
        let text = format!(
            "Your code for Miles & Memories is {code}\n\n\
             It works for 10 minutes. We never ask for it: don't tell it to anyone.\n\
             If you didn't want to sign in, ignore this message.\n"
        );
        match self {
            Self::Smtp { transport, from } => {
                let message = Message::builder()
                    .from(from.clone())
                    .to(Mailbox::new(None, to.as_str().parse()?))
                    .subject(format!("{code} is your Miles & Memories code"))
                    .header(ContentType::TEXT_PLAIN)
                    .body(text)?;
                transport.send(message).await?;
            }
            Self::Log => tracing::warn!(%to, text, "not sent: MM_MAIL is \"log\""),
            Self::Memory(sent) => {
                sent.lock().map_err(|_| "poisoned")?.push((to.clone(), code.to_owned()));
            }
        }
        Ok(())
    }
}
