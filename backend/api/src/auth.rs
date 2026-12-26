//! Accounts and sessions. A code that arrives by e-mail signs people in, so
//! there is no password to keep, to leak or to recover (docs/adr/0007-accounts.md).

use axum::extract::{FromRequestParts, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use mm_domain::{Account, AccountId, CodeRequest, CodeSent, Email, Refusal, Refused, SignIn, SignedIn};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::App;

/// With these, guessing at one address for a day succeeds once in 1,600 days.
const CODES_PER_HOUR: i64 = 5;
const ATTEMPTS: i32 = 5;

pub(crate) fn routes() -> Router<App> {
    Router::new()
        .route("/v1/auth/codes", post(send_code))
        .route("/v1/auth/sessions", post(sign_in))
        .route("/v1/auth/session", delete(sign_out))
        .route("/v1/account", get(account).delete(delete_account))
}

pub(crate) struct Error(Refusal);

impl From<Refusal> for Error {
    fn from(refusal: Refusal) -> Self {
        Self(refusal)
    }
}

impl From<sqlx::Error> for Error {
    fn from(error: sqlx::Error) -> Self {
        tracing::error!(%error, "database");
        Self(Refusal::Failed)
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let status = match self.0 {
            Refusal::WrongCode => StatusCode::FORBIDDEN,
            Refusal::TooManyCodes => StatusCode::TOO_MANY_REQUESTS,
            Refusal::MailFailed => StatusCode::SERVICE_UNAVAILABLE,
            Refusal::SignedOut => StatusCode::UNAUTHORIZED,
            Refusal::Failed => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(Refused { refusal: self.0 })).into_response()
    }
}

/// The same answer for every address, with or without an account.
async fn send_code(State(app): State<App>, Json(request): Json<CodeRequest>) -> Result<Json<CodeSent>, Error> {
    let email = request.email;
    let challenge = Uuid::from_bytes(random()?);
    let code = six_digits()?;

    let mut transaction = app.database.begin().await?;
    // One at a time for each address, so that the count holds.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(email.as_str())
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM sign_in_codes WHERE created_at < now() - interval '1 hour'")
        .execute(&mut *transaction)
        .await?;
    let sent: i64 = sqlx::query_scalar("SELECT count(*) FROM sign_in_codes WHERE email = $1")
        .bind(email.as_str())
        .fetch_one(&mut *transaction)
        .await?;
    if sent >= CODES_PER_HOUR {
        return Err(Refusal::TooManyCodes.into());
    }
    sqlx::query("INSERT INTO sign_in_codes (challenge, email, code_hash) VALUES ($1, $2, $3)")
        .bind(challenge)
        .bind(email.as_str())
        .bind(code_hash(challenge, &code))
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;

    app.mailer.send_code(&email, &code).await.map_err(|error| {
        tracing::error!(%error, "mail");
        Refusal::MailFailed
    })?;
    Ok(Json(CodeSent { challenge }))
}

async fn sign_in(State(app): State<App>, Json(request): Json<SignIn>) -> Result<Json<SignedIn>, Error> {
    let SignIn { challenge, code } = request;
    // Counts the attempt before it looks at the code, so that many at the same
    // time are no more than the limit.
    let found: Option<(String, Vec<u8>)> = sqlx::query_as(
        "UPDATE sign_in_codes SET attempts = attempts + 1
         WHERE challenge = $1 AND NOT used AND attempts < $2 AND created_at > now() - interval '10 minutes'
         RETURNING email, code_hash",
    )
    .bind(challenge)
    .bind(ATTEMPTS)
    .fetch_optional(&app.database)
    .await?;
    let (email, hash) = found.ok_or(Refusal::WrongCode)?;
    if !bool::from(hash.ct_eq(&code_hash(challenge, code.trim()))) {
        return Err(Refusal::WrongCode.into());
    }

    let token = hex(&random::<32>()?);
    let mut transaction = app.database.begin().await?;
    let used = sqlx::query("UPDATE sign_in_codes SET used = true WHERE challenge = $1 AND NOT used")
        .bind(challenge)
        .execute(&mut *transaction)
        .await?;
    if used.rows_affected() == 0 {
        return Err(Refusal::WrongCode.into());
    }
    let id: Uuid = sqlx::query_scalar(
        // The update changes nothing, but returns the row that is there.
        "INSERT INTO accounts (id, email) VALUES ($1, $2)
         ON CONFLICT (email) DO UPDATE SET email = excluded.email RETURNING id",
    )
    .bind(AccountId::generate().as_uuid())
    .bind(&email)
    .fetch_one(&mut *transaction)
    .await?;
    sqlx::query("DELETE FROM sessions WHERE last_used_at < now() - interval '90 days'")
        .execute(&mut *transaction)
        .await?;
    sqlx::query("INSERT INTO sessions (token_hash, account_id) VALUES ($1, $2)")
        .bind(token_hash(&token))
        .bind(id)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(Json(SignedIn { token, account: Account { id: id.into(), email: stored(&email)? } }))
}

async fn sign_out(State(app): State<App>, session: Session) -> Result<StatusCode, Error> {
    sqlx::query("DELETE FROM sessions WHERE token_hash = $1").bind(session.token_hash).execute(&app.database).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn account(session: Session) -> Json<Account> {
    Json(session.account)
}

/// Deletes the account and all that belongs to it, on every device.
async fn delete_account(State(app): State<App>, session: Session) -> Result<StatusCode, Error> {
    let mut transaction = app.database.begin().await?;
    sqlx::query("DELETE FROM sign_in_codes WHERE email = $1")
        .bind(session.account.email.as_str())
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM accounts WHERE id = $1")
        .bind(session.account.id.as_uuid())
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Who asks. A handler that takes this answers nobody else.
pub(crate) struct Session {
    pub(crate) account: Account,
    token_hash: Vec<u8>,
}

impl FromRequestParts<App> for Session {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Error> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or(Refusal::SignedOut)?;
        let token_hash = token_hash(token);
        find_session(&app.database, token_hash).await
    }
}

async fn find_session(database: &PgPool, token_hash: Vec<u8>) -> Result<Session, Error> {
    let found: Option<(Uuid, String, bool)> = sqlx::query_as(
        "SELECT accounts.id, accounts.email, sessions.last_used_at < now() - interval '1 day'
         FROM sessions JOIN accounts ON accounts.id = sessions.account_id
         WHERE sessions.token_hash = $1 AND sessions.last_used_at > now() - interval '90 days'",
    )
    .bind(&token_hash)
    .fetch_optional(database)
    .await?;
    let (id, email, stale) = found.ok_or(Refusal::SignedOut)?;
    if stale {
        // Once a day is enough to know what is still in use.
        sqlx::query("UPDATE sessions SET last_used_at = now() WHERE token_hash = $1")
            .bind(&token_hash)
            .execute(database)
            .await?;
    }
    Ok(Session { account: Account { id: id.into(), email: stored(&email)? }, token_hash })
}

fn stored(email: &str) -> Result<Email, Error> {
    email.parse().map_err(|error| {
        tracing::error!(%error, "an account's address is invalid");
        Refusal::Failed.into()
    })
}

fn random<const N: usize>() -> Result<[u8; N], Error> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|error| {
        tracing::error!(%error, "no random numbers");
        Refusal::Failed
    })?;
    Ok(bytes)
}

fn six_digits() -> Result<String, Error> {
    // The remainder favours some codes by one in 10^13, which helps nobody.
    Ok(format!("{:06}", u64::from_be_bytes(random()?) % 1_000_000))
}

fn code_hash(challenge: Uuid, code: &str) -> Vec<u8> {
    Sha256::new().chain_update(challenge.as_bytes()).chain_update(code).finalize().to_vec()
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token).to_vec()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
