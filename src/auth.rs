use std::{
    collections::HashMap,
    fmt::Write as _,
    sync::Mutex,
    time::{Duration, Instant},
};

use anyhow::{Result, anyhow, ensure};
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier, password_hash::SaltString};
use serde::{Deserialize, Serialize};

use ai_governance_register::model::{Actor, Role};

pub const SESSION_AGE: Duration = Duration::from_secs(8 * 60 * 60);

const LOGIN_ATTEMPTS: u32 = 5;
const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_UNKNOWN_NAMES: usize = 10_000;

#[derive(Deserialize, Serialize)]
pub struct User {
    pub actor: Actor,
    password_hash: String,
}

impl User {
    pub fn new(username: &str, name: &str, role: Role, password: &str) -> Result<Self> {
        ensure!(
            (3..=48).contains(&username.len())
                && username.bytes().all(|byte| byte.is_ascii_lowercase()
                    || byte.is_ascii_digit()
                    || matches!(byte, b'-' | b'_')),
            "Nama pengguna harus 3–48 karakter dengan huruf kecil, angka, tanda hubung, atau garis bawah."
        );
        ensure!(
            !name.trim().is_empty() && name.trim().chars().count() <= 70,
            "Nama tampilan harus diisi, maksimal 70 karakter."
        );
        ensure!(
            (12..=256).contains(&password.len()),
            "Kata sandi harus 12–256 byte."
        );
        let password_hash = hash(password)?;
        Ok(Self {
            actor: Actor {
                username: username.to_owned(),
                name: name.trim().to_owned(),
                role,
            },
            password_hash,
        })
    }
}

fn hash(password: &str) -> Result<String> {
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|error| anyhow!("{error}"))?;
    let salt = SaltString::encode_b64(&random).map_err(|error| anyhow!("{error}"))?;
    Ok(Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|error| anyhow!("{error}"))?
        .to_string())
}

fn matches(password: &str, stored: &str) -> bool {
    password.len() <= 256
        && PasswordHash::new(stored).is_ok_and(|stored| {
            Argon2::default()
                .verify_password(password.as_bytes(), &stored)
                .is_ok()
        })
}

/// Checks passwords. A name without an account takes as long as a wrong password, because a faster
/// answer would reveal which accounts exist.
pub struct PasswordCheck {
    decoy: String,
}

impl PasswordCheck {
    pub fn new() -> Result<Self> {
        Ok(Self { decoy: hash("")? })
    }

    pub fn actor(&self, user: Option<User>, password: &str) -> Option<Actor> {
        let stored = user
            .as_ref()
            .map_or(&self.decoy, |user| &user.password_hash);
        let accepted = matches(password, stored);
        user.filter(|_| accepted).map(|user| user.actor)
    }
}

struct Session {
    actor: Actor,
    expires: Instant,
}

#[derive(Default)]
pub struct Sessions {
    entries: Mutex<HashMap<String, Session>>,
}

impl Sessions {
    pub fn issue(&self, actor: Actor) -> Result<String> {
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|error| anyhow!("{error}"))?;
        let mut token = String::with_capacity(random.len() * 2);
        for byte in random {
            write!(&mut token, "{byte:02x}").expect("writes to String succeed");
        }
        let now = Instant::now();
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| anyhow!("session lock unavailable"))?;
        entries.retain(|_, session| session.expires > now);
        entries.insert(
            token.clone(),
            Session {
                actor,
                expires: now + SESSION_AGE,
            },
        );
        Ok(token)
    }

    pub fn actor(&self, token: &str) -> Option<Actor> {
        self.entries
            .lock()
            .ok()?
            .get(token)
            .filter(|session| session.expires > Instant::now())
            .map(|session| session.actor.clone())
    }

    pub fn revoke(&self, token: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(token);
        }
    }
}

struct Attempts {
    count: u32,
    until: Instant,
    known: bool,
}

/// Limits password guesses per account. The window starts at the first failed attempt, and refused
/// attempts do not extend it.
#[derive(Default)]
pub struct LoginLimiter {
    entries: Mutex<HashMap<String, Attempts>>,
}

impl LoginLimiter {
    /// Counts an attempt, or returns how long to wait. Call this before checking the password, so
    /// that parallel requests cannot get extra guesses, and `reset` once the password is accepted.
    ///
    /// Names without an account are limited too, so the answer does not reveal which accounts exist.
    /// Only so many of those are remembered. Real accounts are always counted.
    pub fn admit(&self, username: &str, known: bool, now: Instant) -> Result<Option<Duration>> {
        let mut entries = self
            .entries
            .lock()
            .map_err(|_| anyhow!("login limiter lock unavailable"))?;
        entries.retain(|_, attempts| attempts.until > now);
        if let Some(attempts) = entries.get_mut(username) {
            if attempts.count >= LOGIN_ATTEMPTS {
                return Ok(Some(attempts.until - now));
            }
            attempts.count += 1;
            return Ok(None);
        }
        if known || entries.values().filter(|entry| !entry.known).count() < MAX_UNKNOWN_NAMES {
            entries.insert(
                username.to_owned(),
                Attempts {
                    count: 1,
                    until: now + LOGIN_WINDOW,
                    known,
                },
            );
        }
        Ok(None)
    }

    pub fn reset(&self, username: &str) {
        if let Ok(mut entries) = self.entries.lock() {
            entries.remove(username);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_password_of_an_existing_account_is_accepted() {
        let check = PasswordCheck::new().unwrap();
        let user = || Some(User::new("akun", "Nama", Role::Auditor, "kata-sandi-benar").unwrap());
        assert_eq!(
            check.actor(user(), "kata-sandi-benar").unwrap().username,
            "akun"
        );
        for password in ["kata-sandi-salah", ""] {
            assert!(check.actor(user(), password).is_none());
            // The empty password matches the decoy, but there is no account to log in to.
            assert!(check.actor(None, password).is_none());
        }
    }

    const SECOND: Duration = Duration::from_secs(1);

    fn admitted(limiter: &LoginLimiter, username: &str, known: bool, now: Instant) -> bool {
        limiter.admit(username, known, now).unwrap().is_none()
    }

    fn exhaust(limiter: &LoginLimiter, username: &str, known: bool, now: Instant) {
        for _ in 0..LOGIN_ATTEMPTS {
            assert!(admitted(limiter, username, known, now));
        }
        assert!(!admitted(limiter, username, known, now));
    }

    #[test]
    fn a_limited_account_waits_until_the_window_ends() {
        for known in [true, false] {
            let limiter = LoginLimiter::default();
            let start = Instant::now();
            exhaust(&limiter, "akun", known, start);
            // Attempts that were refused must not extend the wait.
            let late = start + LOGIN_WINDOW - SECOND;
            assert_eq!(limiter.admit("akun", known, late).unwrap(), Some(SECOND));
            exhaust(&limiter, "akun", known, start + LOGIN_WINDOW);
        }
    }

    #[test]
    fn accounts_are_limited_separately() {
        let limiter = LoginLimiter::default();
        let now = Instant::now();
        exhaust(&limiter, "satu", true, now);
        exhaust(&limiter, "dua", true, now);
        limiter.reset("satu");
        exhaust(&limiter, "satu", true, now);
        assert!(!admitted(&limiter, "dua", true, now));
    }

    #[test]
    fn a_flood_of_unknown_names_neither_grows_memory_nor_frees_an_account() {
        let limiter = LoginLimiter::default();
        let now = Instant::now();
        exhaust(&limiter, "akun", true, now);
        for number in 0..MAX_UNKNOWN_NAMES + 50 {
            // Filled directly, because `admit` scans all entries on every call.
            if number < MAX_UNKNOWN_NAMES {
                let attempts = Attempts {
                    count: 1,
                    until: now + LOGIN_WINDOW,
                    known: false,
                };
                let mut entries = limiter.entries.lock().unwrap();
                entries.insert(format!("tidak-ada-{number}"), attempts);
            } else {
                assert!(admitted(&limiter, &format!("lain-{number}"), false, now));
            }
        }
        assert_eq!(limiter.entries.lock().unwrap().len(), MAX_UNKNOWN_NAMES + 1);
        assert!(!admitted(&limiter, "akun", true, now));
        exhaust(&limiter, "akun-lain", true, now);

        assert!(admitted(&limiter, "baru", false, now + LOGIN_WINDOW));
        assert_eq!(limiter.entries.lock().unwrap().len(), 1);
    }
}
