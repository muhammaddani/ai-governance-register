use std::net::IpAddr;

use anyhow::{Result, ensure};
use axum::http::{HeaderMap, Uri, header};

#[derive(Clone)]
pub struct Origin {
    authority: String,
    value: String,
    secure: bool,
    local: bool,
}

impl Origin {
    pub fn parse(value: &str) -> Result<Self> {
        let uri: Uri = value.parse()?;
        let Some(authority) = uri.authority() else {
            anyhow::bail!("AI_REGISTER_ORIGIN requires a host.")
        };
        ensure!(
            uri.path() == "/" && uri.query().is_none() && !authority.as_str().contains('@'),
            "AI_REGISTER_ORIGIN must contain only a scheme, host, and optional port."
        );
        let secure = match uri.scheme_str() {
            Some("https") => true,
            Some("http") => false,
            _ => anyhow::bail!("AI_REGISTER_ORIGIN must use http or https."),
        };
        let host = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']');
        let local = host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback());
        ensure!(secure || local, "A non-loopback origin requires HTTPS.");
        let value = format!("{}://{authority}", if secure { "https" } else { "http" });
        Ok(Self {
            authority: authority.to_string(),
            value,
            secure,
            local,
        })
    }

    pub fn is_local(&self) -> bool {
        self.local
    }

    pub fn cookie_suffix(&self) -> &'static str {
        if self.secure { "; Secure" } else { "" }
    }

    pub fn accepts_host(&self, uri: &Uri, headers: &HeaderMap) -> bool {
        let expected = self.authority.as_str();
        let accepts = |value: &str| value.eq_ignore_ascii_case(expected);
        let authority = uri.authority().map(|value| value.as_str());
        let host = headers
            .get(header::HOST)
            .and_then(|value| value.to_str().ok());
        match (authority, host) {
            (Some(authority), Some(host)) => accepts(authority) && accepts(host),
            (Some(authority), None) => accepts(authority),
            (None, Some(host)) => accepts(host),
            (None, None) => false,
        }
    }

    pub fn accepts_browser_origin(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::ORIGIN)
            .is_none_or(|value| value.as_bytes().eq_ignore_ascii_case(self.value.as_bytes()))
    }
}
