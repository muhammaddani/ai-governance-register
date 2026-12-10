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
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|error| anyhow!("{error}"))?;
        let salt = SaltString::encode_b64(&random).map_err(|error| anyhow!("{error}"))?;
        let password_hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|error| anyhow!("{error}"))?
            .to_string();
        Ok(Self {
            actor: Actor {
                username: username.to_owned(),
                name: name.trim().to_owned(),
                role,
            },
            password_hash,
        })
    }

    pub fn accepts(&self, password: &str) -> bool {
        password.len() <= 256
            && PasswordHash::new(&self.password_hash).is_ok_and(|stored| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &stored)
                    .is_ok()
            })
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
