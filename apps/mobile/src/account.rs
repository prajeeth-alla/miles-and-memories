//! Signing in and out. Nothing else in the app waits for it: without an
//! account, everything on this phone works.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mm_api_client::{ApiClient, ApiError};
use mm_domain::{Email, Refusal, SignIn, SignedIn};
use slint::{ComponentHandle, SharedString};

use crate::app::{API_URL, Controller, Failure, on, with_controller};
use crate::{AccountProblem, AccountStep, Accounts, App, vault};

#[derive(Default)]
pub(crate) struct AccountState {
    signed_in: RefCell<Option<SignedIn>>,
    /// Belongs to the code that was sent last.
    challenge: Cell<Option<uuid::Uuid>>,
}

pub(crate) fn connect(ui: &App, controller: &Rc<Controller>) {
    let accounts = ui.global::<Accounts>();
    accounts.set_configured(!API_URL.is_empty());
    accounts.on_send_code(on!(controller, c, || c.send_code()));
    accounts.on_sign_in(on!(controller, c, || c.sign_in()));
    accounts.on_sign_out(on!(controller, c, || c.sign_out()));
    accounts.on_delete_account(on!(controller, c, || c.delete_account()));
    if !API_URL.is_empty() {
        controller.resume_session();
    }
}

impl Controller {
    fn with_accounts(&self, action: impl FnOnce(&Accounts<'_>)) {
        self.with_ui(|ui| action(&ui.global::<Accounts>()));
    }

    /// Runs `work` off the UI thread, and `then` with its result back on it.
    /// Until then the forms are busy.
    fn ask_server<T: Send + 'static>(
        &self,
        work: impl FnOnce(&ApiClient) -> T + Send + 'static,
        then: impl FnOnce(&Rc<Controller>, T) + Send + 'static,
    ) {
        let mut busy = true;
        self.with_accounts(|accounts| {
            busy = accounts.get_busy();
            accounts.set_busy(true);
        });
        if busy {
            return;
        }
        std::thread::spawn(move || {
            let result = work(&ApiClient::new(API_URL));
            let _ = slint::invoke_from_event_loop(move || {
                with_controller(|controller| {
                    controller.with_accounts(|accounts| accounts.set_busy(false));
                    then(controller, result);
                });
            });
        });
    }

    fn account_problem(&self, problem: AccountProblem) {
        self.with_accounts(|accounts| accounts.set_problem(problem));
    }

    fn send_code(&self) {
        let mut address = SharedString::default();
        self.with_accounts(|accounts| address = accounts.get_address());
        let Ok(email) = address.parse::<Email>() else {
            return self.account_problem(AccountProblem::Email);
        };
        self.account_problem(AccountProblem::None);
        self.ask_server(
            move |api| api.send_code(email),
            |controller, result| match result {
                Ok(sent) => {
                    controller.account.challenge.set(Some(sent.challenge));
                    controller.with_accounts(|accounts| {
                        accounts.set_code(SharedString::default());
                        // Closed in the meantime, it stays closed.
                        if accounts.get_step() == AccountStep::Email {
                            accounts.set_step(AccountStep::Code);
                        }
                    });
                }
                Err(error) => controller.account_problem(problem(&error)),
            },
        );
    }

    fn sign_in(&self) {
        let mut code = String::new();
        self.with_accounts(|accounts| code = accounts.get_code().trim().to_owned());
        let Some(challenge) = self.account.challenge.get().filter(|_| !code.is_empty()) else {
            return self.account_problem(AccountProblem::WrongCode);
        };
        self.account_problem(AccountProblem::None);
        let directory = self.data_directory.clone();
        let work = move |api: &ApiClient| {
            let signed_in = api.sign_in(&SignIn { challenge, code })?;
            let kept = keep(&directory, &signed_in);
            Ok((signed_in, kept.map_err(|error| error.to_string())))
        };
        self.ask_server(work, |controller, result: Result<_, ApiError>| match result {
            Ok((signed_in, kept)) => {
                if let Err(error) = kept {
                    // Signed in until the app closes.
                    tracing::warn!(error, "the sign-in can't be kept");
                }
                controller.account.challenge.take();
                controller.show_account(Some(signed_in));
                controller.with_accounts(|accounts| accounts.set_step(AccountStep::None));
            }
            Err(error) => controller.account_problem(problem(&error)),
        });
    }

    fn sign_out(&self) {
        let Some(signed_in) = self.account.signed_in.borrow().clone() else { return };
        let directory = self.data_directory.clone();
        let work = move |api: &ApiClient| {
            // Without a connection this phone still forgets it. The server
            // does so after 90 days.
            if let Err(error) = api.sign_out(&signed_in.token) {
                tracing::warn!(%error, "the server wasn't told of the sign-out");
            }
            vault::clear(&directory).map_err(|error| error.to_string())
        };
        self.ask_server(work, |controller, result| match result {
            Ok(()) => {
                controller.account_problem(AccountProblem::None);
                controller.show_account(None);
            }
            Err(error) => {
                tracing::warn!(error, "sign-out");
                controller.account_problem(AccountProblem::Failed);
            }
        });
    }

    fn delete_account(&self) {
        let Some(signed_in) = self.account.signed_in.borrow().clone() else { return };
        let directory = self.data_directory.clone();
        let work = move |api: &ApiClient| {
            api.delete_account(&signed_in.token)?;
            forget(&directory);
            Ok(())
        };
        self.ask_server(work, |controller, result: Result<(), ApiError>| {
            controller.with_accounts(|accounts| accounts.set_step(AccountStep::None));
            match result {
                Ok(()) => {
                    controller.account_problem(AccountProblem::None);
                    controller.show_account(None);
                }
                Err(error) => controller.account_problem(problem(&error)),
            }
        });
    }

    /// Finds the session of last time, and asks the server if it still counts.
    fn resume_session(&self) {
        let directory = self.data_directory.clone();
        let load = move |_: &ApiClient| {
            let secret = vault::load(&directory)
                .and_then(|secret| Ok(secret.map(|secret| serde_json::from_slice::<SignedIn>(&secret)).transpose()?));
            secret.unwrap_or_else(|error| {
                // The keystore's key is gone, for example.
                tracing::warn!(%error, "the sign-in can't be read");
                forget(&directory);
                None
            })
        };
        self.ask_server(load, |controller, signed_in| {
            let Some(signed_in) = signed_in else { return };
            let token = signed_in.token.clone();
            controller.show_account(Some(signed_in));
            let directory = controller.data_directory.clone();
            let check = move |api: &ApiClient| {
                let ended = matches!(api.account(&token), Err(ApiError::Refused(Refusal::SignedOut)));
                if ended {
                    forget(&directory);
                }
                ended
            };
            controller.ask_server(check, |controller, ended| {
                if ended {
                    controller.show_account(None);
                    controller.account_problem(AccountProblem::SignedOut);
                }
            });
        });
    }

    fn show_account(&self, signed_in: Option<SignedIn>) {
        let email = signed_in.as_ref().map(|signed_in| signed_in.account.email.as_str().into()).unwrap_or_default();
        self.with_accounts(|accounts| {
            accounts.set_email(email);
            // The next to sign in may be someone else.
            accounts.set_address(SharedString::default());
        });
        self.account.signed_in.replace(signed_in);
    }
}

fn keep(directory: &std::path::Path, signed_in: &SignedIn) -> Result<(), Failure> {
    vault::save(directory, &serde_json::to_vec(signed_in)?)
}

fn forget(directory: &std::path::Path) {
    if let Err(error) = vault::clear(directory) {
        tracing::warn!(%error, "the sign-in can't be deleted");
    }
}

fn problem(error: &ApiError) -> AccountProblem {
    tracing::warn!(%error, "account");
    match error {
        ApiError::Refused(Refusal::WrongCode) => AccountProblem::WrongCode,
        ApiError::Refused(Refusal::TooManyCodes) => AccountProblem::TooManyCodes,
        ApiError::Refused(Refusal::MailFailed) => AccountProblem::MailFailed,
        ApiError::Refused(Refusal::SignedOut) => AccountProblem::SignedOut,
        ApiError::Unreachable(_) => AccountProblem::Unreachable,
        ApiError::Refused(Refusal::Failed) | ApiError::Status(_) | ApiError::Malformed(_) => AccountProblem::Failed,
    }
}
