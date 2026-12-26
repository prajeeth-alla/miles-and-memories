//! The API as the app sees it, each test with a database of its own. Needs
//! `DATABASE_URL` (docs/setup.md).

#![allow(clippy::unwrap_used, reason = "a test fails by panicking")]

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use mm_api::{App, MIGRATIONS, Mailer};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

struct Api {
    router: Router,
    app: App,
}

impl Api {
    fn new(database: PgPool) -> Self {
        let app = App { database, mailer: Arc::new(Mailer::Memory(Default::default())) };
        Self { router: mm_api::router(app.clone()), app }
    }

    async fn call(&self, method: Method, path: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        let mut request = Request::builder().method(method).uri(path).header("content-type", "application/json");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = self.router.clone().oneshot(request.body(Body::from(body.to_string())).unwrap()).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn ask(&self, email: &str) -> (StatusCode, Value) {
        self.call(Method::POST, "/v1/auth/codes", None, json!({ "email": email })).await
    }

    fn last_code(&self) -> String {
        let Mailer::Memory(sent) = &*self.app.mailer else { unreachable!() };
        sent.lock().unwrap().last().unwrap().1.clone()
    }

    async fn enter(&self, challenge: &Value, code: &str) -> (StatusCode, Value) {
        self.call(Method::POST, "/v1/auth/sessions", None, json!({ "challenge": challenge, "code": code })).await
    }

    async fn sign_in(&self, email: &str) -> (String, Value) {
        let (status, sent) = self.ask(email).await;
        assert_eq!(status, StatusCode::OK);
        let (status, signed_in) = self.enter(&sent["challenge"], &self.last_code()).await;
        assert_eq!(status, StatusCode::OK);
        (signed_in["token"].as_str().unwrap().to_owned(), signed_in["account"].clone())
    }

    async fn account(&self, token: &str) -> (StatusCode, Value) {
        self.call(Method::GET, "/v1/account", Some(token), Value::Null).await
    }

    async fn run(&self, sql: &'static str) {
        sqlx::query(sql).execute(&self.app.database).await.unwrap();
    }
}

fn wrong(code: &str) -> &'static str {
    if code == "000000" { "000001" } else { "000000" }
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn status_needs_no_account_and_unknown_paths_are_not_found(database: PgPool) {
    let api = Api::new(database);
    let (status, body) = api.call(Method::GET, "/v1/status", None, Value::Null).await;
    assert_eq!((status, &body["service"]), (StatusCode::OK, &json!("mm-api")));
    assert_eq!(api.call(Method::GET, "/v1/trips/1", None, Value::Null).await.0, StatusCode::NOT_FOUND);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn a_code_signs_in_once_and_to_the_same_account_each_time(database: PgPool) {
    let api = Api::new(database);
    let (_, sent) = api.ask("Asha@Example.com").await;
    let code = api.last_code();
    let (status, first) = api.enter(&sent["challenge"], &format!(" {code} ")).await;
    assert_eq!((status, &first["account"]["email"]), (StatusCode::OK, &json!("asha@example.com")));
    let (status, again) = api.enter(&sent["challenge"], &code).await;
    assert_eq!((status, &again["refusal"]), (StatusCode::FORBIDDEN, &json!("wrong_code")));

    let (token, account) = api.sign_in("asha@example.com").await;
    assert_eq!(account, first["account"]);
    assert_ne!(first["token"], json!(token));
    assert_eq!(api.account(&token).await, (StatusCode::OK, account));
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn five_wrong_guesses_end_a_code(database: PgPool) {
    let api = Api::new(database);
    let (_, sent) = api.ask("asha@example.com").await;
    let code = api.last_code();
    let guesses = (0..20).map(|_| api.enter(&sent["challenge"], wrong(&code)));
    for (status, _) in futures_util::future::join_all(guesses).await {
        assert_eq!(status, StatusCode::FORBIDDEN);
    }
    assert_eq!(api.enter(&sent["challenge"], &code).await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn a_code_works_only_with_its_own_challenge_and_for_ten_minutes(database: PgPool) {
    let api = Api::new(database);
    let (_, first) = api.ask("asha@example.com").await;
    let first_code = api.last_code();
    // Someone else asks for the same address, and can't disturb the first.
    let (_, second) = api.ask("asha@example.com").await;
    if api.last_code() != first_code {
        assert_eq!(api.enter(&second["challenge"], &first_code).await.0, StatusCode::FORBIDDEN);
    }
    assert_eq!(api.enter(&first["challenge"], &first_code).await.0, StatusCode::OK);

    api.run("UPDATE sign_in_codes SET created_at = now() - interval '11 minutes'").await;
    assert_eq!(api.enter(&second["challenge"], &api.last_code()).await.0, StatusCode::FORBIDDEN);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn an_address_gets_five_codes_an_hour(database: PgPool) {
    let api = Api::new(database);
    let answers = futures_util::future::join_all((0..8).map(|_| api.ask("asha@example.com"))).await;
    assert_eq!(answers.iter().filter(|(status, _)| *status == StatusCode::OK).count(), 5);
    let (status, body) = api.ask("ASHA@example.com").await;
    assert_eq!((status, &body["refusal"]), (StatusCode::TOO_MANY_REQUESTS, &json!("too_many_codes")));
    assert_eq!(api.ask("ben@example.com").await.0, StatusCode::OK);
    api.run("UPDATE sign_in_codes SET created_at = now() - interval '61 minutes'").await;
    assert_eq!(api.ask("asha@example.com").await.0, StatusCode::OK);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn nobody_gets_in_without_a_session(database: PgPool) {
    let api = Api::new(database);
    for method in [Method::GET, Method::DELETE] {
        let (status, body) = api.call(method.clone(), "/v1/account", None, Value::Null).await;
        assert_eq!((status, &body["refusal"]), (StatusCode::UNAUTHORIZED, &json!("signed_out")));
        let made_up = "0".repeat(64);
        let (status, _) = api.call(method, "/v1/account", Some(&made_up), Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let (token, _) = api.sign_in("asha@example.com").await;
    api.run("UPDATE sessions SET last_used_at = now() - interval '91 days'").await;
    assert_eq!(api.account(&token).await.0, StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn the_database_holds_no_token_and_no_code(database: PgPool) {
    let api = Api::new(database);
    let (token, _) = api.sign_in("asha@example.com").await;
    let code = api.last_code();
    let (sessions, codes): (String, String) = sqlx::query_as(
        "SELECT (SELECT string_agg(s::text, '') FROM sessions s), (SELECT string_agg(code_hash::text, '') FROM sign_in_codes)",
    )
    .fetch_one(&api.app.database)
    .await
    .unwrap();
    assert!(!sessions.contains(&token));
    let code_as_bytes: String = code.bytes().map(|byte| format!("{byte:02x}")).collect();
    assert!(!codes.contains(&code_as_bytes));
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn signing_out_ends_one_session_and_deleting_the_account_all(database: PgPool) {
    let api = Api::new(database);
    let (phone, account) = api.sign_in("asha@example.com").await;
    let (tablet, _) = api.sign_in("asha@example.com").await;
    let (ben, _) = api.sign_in("ben@example.com").await;

    assert_eq!(api.call(Method::DELETE, "/v1/auth/session", Some(&phone), Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(api.account(&phone).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(api.account(&tablet).await.0, StatusCode::OK);

    assert_eq!(api.call(Method::DELETE, "/v1/account", Some(&tablet), Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(api.account(&tablet).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(api.account(&ben).await.0, StatusCode::OK);
    // The address is free again, for a new account.
    assert_ne!(api.sign_in("asha@example.com").await.1["id"], account["id"]);
}

#[sqlx::test(migrator = "MIGRATIONS")]
async fn what_is_not_an_address_or_too_large_is_refused(database: PgPool) {
    let api = Api::new(database);
    assert_eq!(api.ask("asha@example.com\r\nBcc: x@example.com").await.0, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(api.ask(&"a".repeat(20_000)).await.0, StatusCode::PAYLOAD_TOO_LARGE);
}

#[test]
fn mail_is_never_sent_in_the_clear() {
    assert!(Mailer::new("smtp://user:secret@mail.example.com", Some("trips@example.com")).is_err());
    assert!(Mailer::new("smtps://user:secret@mail.example.com", None).is_err());
}
