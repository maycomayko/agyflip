//! 识别桌面端当前使用的登录存储。统一登录只更新已存在的凭据副本。

use std::cell::Cell;
use std::path::{Path, PathBuf};

use super::credential::{Bundle, CONSUMER_AUTH_METHOD};
use super::credential_file;
use super::install::Install;
use crate::error::{Error, Result};
use crate::{secret_store, transaction};

const SERVICE: &str = "gemini";
const LEGACY: &str = "antigravity";
const UNIFIED: &str = "antigravity-unified";
const MARKER: &str = "antigravity-unified-session";
const FALLBACK: &str = "jetski-standalone-oauth-token";
const UNIFIED_FILE: &str = "jetski-standalone-oauth-token-unified";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Legacy,
    Unified {
        marker: bool,
        keyring: bool,
        file: bool,
    },
}

pub struct Session {
    layout: Layout,
    pub bundle: Option<Bundle>,
    secondary: Option<Bundle>,
}

fn gemini_dir() -> Result<PathBuf> {
    std::env::home_dir()
        .map(|home| home.join(".gemini"))
        .ok_or_else(|| Error::Invalid("home directory is unknown".into()))
}

pub fn read(install: &Install) -> Result<Session> {
    read_from(
        &gemini_dir()?,
        || install.version(),
        |account| secret_store::get(SERVICE, account),
    )
}

fn read_from(
    dir: &Path,
    version: impl FnOnce() -> Result<String>,
    get: impl Fn(&str) -> Result<Option<String>>,
) -> Result<Session> {
    snapshot(dir, version, get).map(|(session, _)| session)
}

fn snapshot(
    dir: &Path,
    version: impl FnOnce() -> Result<String>,
    get: impl Fn(&str) -> Result<Option<String>>,
) -> Result<(Session, CredentialCopies)> {
    let marker = credential_file::marker(dir, MARKER)?;
    let keyring = get(UNIFIED)?;
    if !marker && keyring.is_none() && !requires_unified(&version()?)? {
        let copies = CredentialCopies::read(&dir.join(FALLBACK), get(LEGACY)?)?;
        let raw = copies.keyring.as_deref().or(copies.fallback.as_deref());
        return Ok((
            Session {
                layout: Layout::Legacy,
                bundle: raw.map(Bundle::decode).transpose()?,
                secondary: None,
            },
            copies,
        ));
    }
    let copies = CredentialCopies::read(&dir.join(UNIFIED_FILE), keyring)?;
    // 退出统一登录后可能留下旧文件。没有客户端建立的标记时不能据此恢复登录。
    if !marker && copies.fallback.is_some() {
        return Err(Error::CredentialConflict);
    }
    let prefer_file = credential_file::recent_timeout(dir)?;
    if prefer_file && copies.fallback.is_none() && copies.keyring.is_some() {
        return Err(Error::CredentialConflict);
    }
    let layout = Layout::Unified {
        marker,
        keyring: copies.keyring.is_some(),
        file: copies.fallback.is_some(),
    };
    let decode = |raw: &str| Bundle::decode(raw).map_err(|_| Error::CredentialConflict);
    let mut bundle = copies.keyring.as_deref().map(decode).transpose()?;
    // 文件只能是原始 JSON。钥匙串的封装格式在这里不能作为有效登录。
    let mut secondary = copies
        .fallback
        .as_deref()
        .map(serde_json::from_str::<Bundle>)
        .transpose()
        .map_err(|_| Error::CredentialConflict)?;
    if bundle.is_none() || prefer_file {
        std::mem::swap(&mut bundle, &mut secondary);
    }
    let session = Session {
        layout,
        bundle,
        secondary,
    };
    if let Some(current) = &session.bundle {
        if let Some(other) = &session.secondary {
            if !same_grant(current, other)
                || !matches!((writer(current), writer(other)), (Ok(a), Ok(b)) if a == b)
            {
                return Err(Error::CredentialConflict);
            }
        } else if copies.fallback.is_some() {
            writer(current).map_err(|_| Error::CredentialConflict)?;
        } else {
            writer(current)?;
        }
    }
    Ok((session, copies))
}

fn requires_unified(version: &str) -> Result<bool> {
    let mut parts = version.split('.');
    let mut number = || {
        parts
            .next()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or(Error::SignInRequired)
    };
    Ok((number()?, number()?) >= (2, 40))
}

fn writer(bundle: &Bundle) -> Result<&str> {
    if bundle.auth_method.as_deref() != Some(CONSUMER_AUTH_METHOD)
        || bundle.extra.get("unified").and_then(|v| v.as_bool()) != Some(true)
        || bundle.token.access_token.trim().is_empty()
        || bundle.token.refresh_token.trim().is_empty()
    {
        return Err(Error::SignInRequired);
    }
    bundle
        .extra
        .get("writer_id")
        .and_then(|v| v.as_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or(Error::SignInRequired)
}

/// 允许同一授权的访问令牌在后台刷新，不能靠相同的显示名或邮箱判定授权一致。
fn same_grant(a: &Bundle, b: &Bundle) -> bool {
    let left = a.claims();
    let right = b.claims();
    let emails = [
        a.id_token_email.as_deref(),
        b.id_token_email.as_deref(),
        left.as_ref().and_then(|c| c.email.as_deref()),
        right.as_ref().and_then(|c| c.email.as_deref()),
    ];
    let mut present = emails.into_iter().flatten();
    a.token.refresh_token == b.token.refresh_token
        && present
            .next()
            .is_none_or(|first| present.all(|email| first.eq_ignore_ascii_case(email)))
        && left
            .as_ref()
            .zip(right.as_ref())
            .is_none_or(|(x, y)| x.sub == y.sub)
}

#[derive(PartialEq, Eq)]
struct CredentialCopies {
    keyring: Option<String>,
    fallback: Option<String>,
}

impl CredentialCopies {
    fn read(path: &Path, keyring: Option<String>) -> Result<Self> {
        Ok(Self {
            keyring,
            fallback: credential_file::read(path)?,
        })
    }
}

impl Session {
    pub fn is_unified(&self) -> bool {
        matches!(self.layout, Layout::Unified { .. })
    }

    pub fn writer_id(&self) -> Result<Option<&str>> {
        if !self.is_unified() {
            return Ok(None);
        }
        writer(self.bundle.as_ref().ok_or(Error::SignInRequired)?).map(Some)
    }

    pub fn same_layout(&self, other: &Self) -> bool {
        self.layout == other.layout
    }

    pub fn same_sign_in(&self, other: &Self) -> Result<bool> {
        Ok(self.same_layout(other)
            && self.writer_id()? == other.writer_id()?
            && self.bundle.is_some() == other.bundle.is_some()
            && self
                .credentials()
                .zip(other.credentials())
                .all(|(a, b)| same_grant(a, b)))
    }

    pub fn credentials(&self) -> impl Iterator<Item = &Bundle> {
        self.bundle.iter().chain(&self.secondary)
    }

    /// 仅在 Antigravity 完全退出后调用。其他客户端可能同时修改统一登录。
    pub fn replace(&self, install: &Install, target: &Bundle) -> Result<()> {
        self.replace_in(
            &gemini_dir()?,
            || install.version(),
            target,
            |account| secret_store::get(SERVICE, account),
            |account, value| match value {
                Some(value) => secret_store::set(SERVICE, account, value),
                None => secret_store::delete(SERVICE, account),
            },
        )
    }

    fn replace_in(
        &self,
        dir: &Path,
        version: impl FnOnce() -> Result<String>,
        target: &Bundle,
        get: impl Fn(&str) -> Result<Option<String>>,
        set: impl Fn(&str, Option<&str>) -> Result<()>,
    ) -> Result<()> {
        let (current, previous) = snapshot(dir, version, &get)?;
        if !self.same_sign_in(&current)? {
            return Err(Error::VerifyFailed);
        }
        let (account, path, keyring, file) = match self.layout {
            Layout::Legacy => (LEGACY, dir.join(FALLBACK), true, true),
            Layout::Unified { keyring, file, .. } => {
                if Some(writer(target)?) != self.writer_id()? {
                    return Err(Error::VerifyFailed);
                }
                (UNIFIED, dir.join(UNIFIED_FILE), keyring, file)
            }
        };
        let copies = CredentialCopies {
            keyring: keyring.then(|| target.to_keyring_value()).transpose()?,
            fallback: file.then(|| target.to_json()).transpose()?,
        };
        replace_copies(
            &path,
            &previous,
            &copies,
            || get(account),
            |value| set(account, value),
            || {
                if let Layout::Unified { marker, .. } = self.layout
                    && (credential_file::marker(dir, MARKER)? != marker
                        || (!file && credential_file::recent_timeout(dir)?))
                {
                    return Err(Error::VerifyFailed);
                }
                Ok(())
            },
        )
    }
}

/// 每次提交和回滚都比较写入前后的原始内容。未写过的位置只能检查，不能覆盖。
fn replace_copies(
    path: &Path,
    previous: &CredentialCopies,
    target: &CredentialCopies,
    read_keyring: impl Fn() -> Result<Option<String>>,
    write_keyring: impl Fn(Option<&str>) -> Result<()>,
    check_layout: impl Fn() -> Result<()>,
) -> Result<()> {
    let keyring_attempted = Cell::new(false);
    let file_written = Cell::new(false);
    transaction::apply(
        || {
            check_layout()?;
            if CredentialCopies::read(path, read_keyring()?)? != *previous {
                return Err(Error::VerifyFailed);
            }
            if let Some(value) = &target.keyring {
                keyring_attempted.set(true);
                write_keyring(Some(value))?;
            }
            if let Some(value) = &target.fallback {
                credential_file::replace(path, previous.fallback.as_deref(), Some(value))?;
                file_written.set(true);
            }
            if CredentialCopies::read(path, read_keyring()?)? != *target {
                return Err(Error::VerifyFailed);
            }
            check_layout()
        },
        || {
            // 各自恢复，任一失败仍尝试另一份。保留并发登录和其他客户端创建的文件。
            let file = if file_written.get() {
                credential_file::replace(
                    path,
                    target.fallback.as_deref(),
                    previous.fallback.as_deref(),
                )
                .and_then(|_| {
                    if credential_file::read(path)? != previous.fallback {
                        return Err(Error::VerifyFailed);
                    }
                    Ok(())
                })
            } else {
                Ok(())
            };
            if keyring_attempted.get() {
                let observed = read_keyring()?;
                if observed != previous.keyring {
                    if observed != target.keyring
                        && observed
                            .as_deref()
                            .is_none_or(|raw| Bundle::decode(raw).is_ok())
                    {
                        log::warn!("Another client changed the sign-in during verification");
                    } else {
                        write_keyring(previous.keyring.as_deref())?;
                        if read_keyring()? != previous.keyring {
                            return Err(Error::VerifyFailed);
                        }
                    }
                }
            }
            file
        },
    )
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
