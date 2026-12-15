//! The credential Antigravity is currently signed in with.
//!
//! 统一登录只读写系统凭据。旧版登录还会在磁盘上维护一份备用凭据。

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::antigravity::credential::{Bundle, CONSUMER_AUTH_METHOD};
use crate::antigravity::install::Install;
use crate::error::{Error, Result};
use crate::secret_store;
use crate::transaction;

const SERVICE: &str = "gemini";
const LEGACY: &str = "antigravity";
const UNIFIED: &str = "antigravity-unified";
const MARKER: &str = "antigravity-unified-session";
const FALLBACK: &str = "jetski-standalone-oauth-token";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Legacy,
    Unified { marker: bool },
}

pub struct Session {
    layout: Layout,
    pub bundle: Option<Bundle>,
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
    let (layout, keyring) = select_keyring(dir, version, get)?;
    let raw = match (layout, keyring) {
        (Layout::Legacy, None) => read_fallback(&dir.join(FALLBACK))?,
        (_, keyring) => keyring,
    };
    Session::decode(layout, raw.as_deref())
}

fn select_keyring(
    dir: &Path,
    version: impl FnOnce() -> Result<String>,
    get: impl Fn(&str) -> Result<Option<String>>,
) -> Result<(Layout, Option<String>)> {
    let marker = dir.join(MARKER).try_exists()?;
    let unified = get(UNIFIED)?;
    // 统一登录退出后标记也可能消失。2.40 系列上避免重新采纳残留的旧账号。
    if unified.is_some() || marker || requires_unified(&version()?)? {
        return Ok((Layout::Unified { marker }, unified));
    }
    Ok((Layout::Legacy, get(LEGACY)?))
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

fn read_fallback(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(raw) => Ok(Some(raw)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

#[derive(PartialEq, Eq)]
struct CredentialCopies {
    keyring: Option<String>,
    fallback: Option<String>,
}

impl CredentialCopies {
    fn read(path: Option<&Path>, keyring: Option<String>) -> Result<Self> {
        Ok(Self {
            keyring,
            fallback: path.map(read_fallback).transpose()?.flatten(),
        })
    }

    fn write_fallback(&self, path: &Path) -> Result<()> {
        match &self.fallback {
            Some(value) => write_private_file(path, value.as_bytes()),
            None => match fs::remove_file(path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            },
        }
    }

    fn verify(
        &self,
        path: Option<&Path>,
        read_keyring: &impl Fn() -> Result<Option<String>>,
    ) -> Result<()> {
        if &Self::read(path, read_keyring()?)? == self {
            Ok(())
        } else {
            Err(Error::VerifyFailed)
        }
    }
}

impl Session {
    fn decode(layout: Layout, raw: Option<&str>) -> Result<Self> {
        let session = Self {
            layout,
            bundle: raw.map(Bundle::decode).transpose()?,
        };
        if session.is_unified() && session.bundle.is_some() {
            session.writer_id()?;
        }
        Ok(session)
    }

    pub fn is_unified(&self) -> bool {
        matches!(self.layout, Layout::Unified { .. })
    }

    /// 首次统一登录由客户端建立，缺少元数据时在关停桌面端前报错。
    pub fn writer_id(&self) -> Result<Option<&str>> {
        if !self.is_unified() {
            return Ok(None);
        }
        let current = self.bundle.as_ref().ok_or(Error::SignInRequired)?;
        if current.auth_method.as_deref() != Some(CONSUMER_AUTH_METHOD)
            || current.extra.get("unified").and_then(|v| v.as_bool()) != Some(true)
        {
            return Err(Error::SignInRequired);
        }
        let writer = current
            .extra
            .get("writer_id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or(Error::SignInRequired)?;
        Ok(Some(writer))
    }

    pub fn same_layout(&self, other: &Self) -> bool {
        self.layout == other.layout
    }

    /// 仅在 Antigravity 完全退出后调用。统一登录可能被其他客户端同时修改。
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
        let (layout, keyring) = select_keyring(dir, version, &get)?;
        if layout != self.layout {
            return Err(Error::VerifyFailed);
        }
        let (account, path) = match layout {
            Layout::Legacy => (LEGACY, Some(dir.join(FALLBACK))),
            Layout::Unified { .. } => (UNIFIED, None),
        };
        let previous = CredentialCopies::read(path.as_deref(), keyring)?;
        let current = Session::decode(
            layout,
            previous.keyring.as_deref().or(previous.fallback.as_deref()),
        )?;
        if self.writer_id()? != current.writer_id()?
            || self.bundle.as_ref().map(|b| &b.token.refresh_token)
                != current.bundle.as_ref().map(|b| &b.token.refresh_token)
        {
            return Err(Error::VerifyFailed);
        }
        let copies = CredentialCopies {
            keyring: Some(target.to_keyring_value()?),
            fallback: path.as_ref().map(|_| target.to_json()).transpose()?,
        };
        replace_copies(
            path.as_deref(),
            &previous,
            &copies,
            || get(account),
            |value| set(account, value),
        )
    }
}

fn replace_copies(
    path: Option<&Path>,
    previous: &CredentialCopies,
    target: &CredentialCopies,
    read_keyring: impl Fn() -> Result<Option<String>>,
    write_keyring: impl Fn(Option<&str>) -> Result<()>,
) -> Result<()> {
    transaction::apply(
        || {
            write_keyring(target.keyring.as_deref())?;
            if let Some(path) = path {
                target.write_fallback(path)?;
            }
            target.verify(path, &read_keyring)
        },
        || {
            // 其他客户端可能在写入与读回之间完成了登录。保留它写入的有效会话。
            if path.is_none() {
                let observed = read_keyring()?;
                if observed == previous.keyring {
                    return Ok(());
                }
                if observed != target.keyring
                    && observed
                        .as_deref()
                        .is_some_and(|raw| Bundle::decode(raw).is_ok())
                {
                    log::warn!("Another client changed the unified sign-in during verification");
                    return Ok(());
                }
            }
            log::warn!("Antigravity credential switch failed; restoring the previous copies");
            // 尽力恢复两份凭据，即使其中一个位置失败。
            let keyring = write_keyring(previous.keyring.as_deref());
            let fallback = path.map(|path| previous.write_fallback(path)).transpose();
            keyring.and(fallback)?;
            previous.verify(path, &read_keyring)
        },
    )
}

/// 原子替换文件，临时文件只允许当前用户访问。
fn write_private_file(path: &Path, contents: &[u8]) -> Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| Error::Invalid("credential path has no parent".into()))?;
    fs::create_dir_all(dir)?;
    let mut nonce = [0; 8];
    getrandom::fill(&mut nonce).map_err(|err| Error::Invalid(err.to_string()))?;
    let tmp = dir.join(format!(
        ".orbitswitch-{:016x}.tmp",
        u64::from_ne_bytes(nonce)
    ));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    result.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    fn account(name: &str) -> Bundle {
        Bundle::decode(
            &serde_json::json!({
                "auth_method": "consumer",
                "id_token_email": format!("{name}@example.invalid"),
                "token": {"access_token": name, "refresh_token": format!("refresh-{name}")}
            })
            .to_string(),
        )
        .unwrap()
    }

    fn unified(name: &str) -> String {
        let mut bundle = account(name);
        bundle.set_unified_writer("test-writer");
        bundle.extra.insert("private_field".into(), name.into());
        bundle.to_keyring_value().unwrap()
    }

    fn version() -> Result<String> {
        Ok("2.40.1".into())
    }

    #[test]
    fn unified_switches_both_ways_and_leaves_files_alone() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join(MARKER);
        let fallback = dir.path().join(FALLBACK);
        fs::write(&fallback, "legacy data").unwrap();
        fs::write(&marker, []).unwrap();
        let keyring = RefCell::new(unified("first"));
        let get = |key: &str| {
            assert_eq!(key, UNIFIED);
            Ok(Some(keyring.borrow().clone()))
        };
        for name in ["second", "first"] {
            let session = read_from(dir.path(), version, get).unwrap();
            let mut target = account(name);
            target.set_unified_writer(session.writer_id().unwrap().unwrap());
            session
                .replace_in(dir.path(), version, &target, get, |key, value| {
                    assert_eq!(key, UNIFIED);
                    *keyring.borrow_mut() = value.unwrap().into();
                    Ok(())
                })
                .unwrap();
            let reopened = read_from(dir.path(), version, get).unwrap();
            assert!(session.same_layout(&reopened));
            assert_eq!(reopened.writer_id().unwrap(), Some("test-writer"));
            let saved = reopened.bundle.unwrap();
            assert_eq!(saved.token.refresh_token, target.token.refresh_token);
            assert!(!saved.extra.contains_key("private_field"));
            assert_eq!(fs::metadata(&marker).unwrap().len(), 0);
            assert_eq!(fs::read_to_string(&fallback).unwrap(), "legacy data");
        }
    }

    #[test]
    fn incomplete_unified_session_never_adopts_stale_legacy_sign_in() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FALLBACK), account("old").to_json().unwrap()).unwrap();
        for version in ["2.40.1", "2.100.0", "3.0.0", "2.35.2"] {
            if version == "2.35.2" {
                fs::write(dir.path().join(MARKER), []).unwrap();
            }
            let session = read_from(
                dir.path(),
                || Ok(version.into()),
                |key| {
                    assert_eq!(key, UNIFIED);
                    Ok(None)
                },
            )
            .unwrap();
            assert!(session.bundle.is_none());
            assert!(matches!(session.writer_id(), Err(Error::SignInRequired)));
        }
        assert!(read_from(dir.path(), version, |_| Ok(Some("bad json".into()))).is_err());
        let mut incomplete = account("missing");
        incomplete.extra.insert("unified".into(), true.into());
        let session = read_from(dir.path(), version, |_| Ok(Some(incomplete.to_json()?)));
        assert!(matches!(session, Err(Error::SignInRequired)));
    }

    #[test]
    fn competing_sign_in_or_marker_change_aborts_before_writing() {
        let dir = tempfile::tempdir().unwrap();
        let session = read_from(dir.path(), version, |_| Ok(Some(unified("first")))).unwrap();
        let mut target = account("second");
        target.set_unified_writer("test-writer");
        for name in ["third", "first"] {
            if name == "first" {
                fs::write(dir.path().join(MARKER), []).unwrap();
            }
            let result = session.replace_in(
                dir.path(),
                version,
                &target,
                |_| Ok(Some(unified(name))),
                |_, _| panic!("concurrent sign-in must survive"),
            );
            assert!(matches!(result, Err(Error::VerifyFailed)));
        }
    }

    #[test]
    fn rollback_preserves_a_concurrent_valid_unified_login() {
        let previous = CredentialCopies {
            keyring: Some(unified("first")),
            fallback: None,
        };
        let target = CredentialCopies {
            keyring: Some(unified("second")),
            fallback: None,
        };
        let writes = std::cell::Cell::new(0);
        let result = replace_copies(
            None,
            &previous,
            &target,
            || Ok(Some(unified("third"))),
            |_| {
                writes.set(writes.get() + 1);
                Ok(())
            },
        );
        assert!(matches!(result, Err(Error::VerifyFailed)));
        assert_eq!(writes.get(), 1);
    }

    #[test]
    fn unified_readback_failure_restores_only_the_original_keyring_entry() {
        let dir = tempfile::tempdir().unwrap();
        let original = unified("first");
        let keyring = RefCell::new(original.clone());
        let get = |_: &str| Ok(Some(keyring.borrow().clone()));
        let session = read_from(dir.path(), version, get).unwrap();
        let mut target = account("second");
        target.set_unified_writer("test-writer");
        let result = session.replace_in(dir.path(), version, &target, get, |key, value| {
            assert_eq!(key, UNIFIED);
            *keyring.borrow_mut() = if value == Some(&original) {
                original.clone()
            } else {
                "truncated".into()
            };
            Ok(())
        });
        assert!(matches!(result, Err(Error::VerifyFailed)));
        assert_eq!(*keyring.borrow(), original);
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn legacy_fallback_login_still_switches_both_copies() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FALLBACK);
        fs::write(&path, account("first").to_json().unwrap()).unwrap();
        let keyring = RefCell::new(None::<String>);
        let get = |key: &str| {
            Ok(if key == LEGACY {
                keyring.borrow().clone()
            } else {
                None
            })
        };
        let old_version = || Ok("2.35.2".into());
        let session = read_from(dir.path(), old_version, get).unwrap();
        assert_eq!(session.writer_id().unwrap(), None);
        assert_eq!(session.bundle.as_ref().unwrap().token.access_token, "first");
        let target = account("second");
        session
            .replace_in(dir.path(), old_version, &target, get, |key, value| {
                assert_eq!(key, LEGACY);
                *keyring.borrow_mut() = value.map(str::to_owned);
                Ok(())
            })
            .unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), target.to_json().unwrap());
        assert_eq!(*keyring.borrow(), Some(target.to_keyring_value().unwrap()));
        assert!(!dir.path().join(MARKER).exists());
    }

    #[test]
    fn failed_readback_restores_keyring_and_original_fallback_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("credential");
        for original in [None, Some("original file\n")] {
            let keyring = RefCell::new(Some("original keyring".to_owned()));
            let read = || Ok(keyring.borrow().clone());
            if let Some(raw) = original {
                fs::write(&path, raw).unwrap();
            }
            let target = CredentialCopies {
                keyring: Some("target keyring".into()),
                fallback: Some("target file".into()),
            };
            let previous = CredentialCopies::read(Some(&path), read().unwrap()).unwrap();
            let result = replace_copies(Some(&path), &previous, &target, read, |raw| {
                let raw = raw.map(|value| {
                    if value == "target keyring" {
                        "wrong readback"
                    } else {
                        value
                    }
                    .to_owned()
                });
                *keyring.borrow_mut() = raw;
                Ok(())
            });
            assert!(matches!(result, Err(Error::VerifyFailed)));
            assert_eq!(keyring.borrow().as_deref(), Some("original keyring"));
            assert_eq!(read_fallback(&path).unwrap().as_deref(), original);
        }
    }
}
