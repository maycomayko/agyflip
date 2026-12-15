//! The credential bundle Antigravity persists after a sign-in (`token`,
//! `auth_method`, `id_token`, plus any extra fields preserved round-trip).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{Local, SecondsFormat, TimeDelta};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::google::oauth::{self, IdClaims, Profile, TokenGrant};

/// Prefix go-keyring adds on macOS before base64-encoding the value.
const KEYRING_PREFIX: &str = "go-keyring-base64:";
/// What Antigravity records for a personal Google account sign-in.
pub const CONSUMER_AUTH_METHOD: &str = "consumer";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bundle {
    pub token: Token,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auth_method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id_token_email: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Token {
    pub access_token: String,
    #[serde(default)]
    pub token_type: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expiry: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Bundle {
    /// Builds the bundle Antigravity expects from a fresh token grant.
    pub fn from_grant(
        grant: &TokenGrant,
        refresh_token: &str,
        profile: &Profile,
    ) -> Result<Bundle> {
        if profile.email.trim().is_empty() {
            return Err(Error::Invalid(
                "Google returned no target account email".into(),
            ));
        }
        let expiry = Local::now() + TimeDelta::seconds(grant.expires_in);
        Ok(Bundle {
            token: Token {
                access_token: grant.access_token.clone(),
                token_type: "Bearer".into(),
                refresh_token: refresh_token.to_owned(),
                expiry: Some(expiry.to_rfc3339_opts(SecondsFormat::AutoSi, false)),
                extra: Map::new(),
            },
            auth_method: Some(CONSUMER_AUTH_METHOD.to_owned()),
            id_token: grant.id_token.clone(),
            id_token_email: Some(profile.email.clone()),
            extra: Map::new(),
        })
    }

    /// 只沿用客户端生成的会话元数据，避免复制上一个账号的私有字段。
    pub fn set_unified_writer(&mut self, writer: &str) {
        self.extra.insert("unified".into(), true.into());
        self.extra.insert("writer_id".into(), writer.into());
    }

    /// Parses either the keyring encoding or plain JSON.
    pub fn decode(raw: &str) -> Result<Bundle> {
        let raw = raw.trim();
        match raw.strip_prefix(KEYRING_PREFIX) {
            Some(encoded) => {
                let bytes = STANDARD
                    .decode(encoded)
                    .map_err(|err| Error::Invalid(format!("keyring value is not base64: {err}")))?;
                Ok(serde_json::from_slice(&bytes)?)
            }
            None => Ok(serde_json::from_str(raw)?),
        }
    }

    /// Plain JSON, as written to the fallback file.
    pub fn to_json(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// The value go-keyring would store on this platform.
    pub fn to_keyring_value(&self) -> Result<String> {
        let json = self.to_json()?;
        if cfg!(target_os = "macos") {
            Ok(format!("{KEYRING_PREFIX}{}", STANDARD.encode(json)))
        } else {
            Ok(json)
        }
    }

    pub fn claims(&self) -> Option<IdClaims> {
        self.id_token.as_deref().and_then(IdClaims::parse)
    }

    pub async fn profile(&self, http: &reqwest::Client) -> Result<Profile> {
        oauth::profile(http, &self.token.access_token, self.id_token.as_deref()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"token":{"access_token":"a","token_type":"Bearer","refresh_token":"r","expiry":"2026-10-03T17:52:30.076579+08:00","future":1},"auth_method":"consumer","id_token":"x.y.z","other":true}"#;

    #[test]
    fn round_trips_keyring_encoding_and_keeps_unknown_fields() {
        let bundle = Bundle::decode(SAMPLE).unwrap();
        let again = Bundle::decode(&bundle.to_keyring_value().unwrap()).unwrap();
        assert_eq!(again.token.refresh_token, "r");
        assert_eq!(again.token.extra["future"], 1);
        assert_eq!(again.extra["other"], true);
        assert_eq!(again.auth_method.as_deref(), Some(CONSUMER_AUTH_METHOD));
    }

    #[test]
    fn from_grant_matches_go_time_format() {
        let grant = TokenGrant {
            access_token: "a".into(),
            expires_in: 3599,
            refresh_token: None,
            id_token: None,
        };
        let profile = Profile {
            id: "test-account".into(),
            email: "switch-target@example.invalid".into(),
            ..Profile::default()
        };
        let bundle = Bundle::from_grant(&grant, "r", &profile).unwrap();
        let payload: Value = serde_json::from_str(&bundle.to_json().unwrap()).unwrap();
        assert_eq!(payload["id_token_email"], profile.email);
        assert_eq!(payload["auth_method"], CONSUMER_AUTH_METHOD);
        assert!(payload.get("id_token").is_none());
        assert!(Bundle::from_grant(&grant, "r", &Profile::default()).is_err());
        let expiry = bundle.token.expiry.unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(&expiry).is_ok());
        assert!(
            !expiry.ends_with('Z'),
            "Go writes the local offset: {expiry}"
        );
    }
}
