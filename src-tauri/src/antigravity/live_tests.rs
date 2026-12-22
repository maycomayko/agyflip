use std::cell::RefCell;
use std::fs;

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
        assert!(!dir.path().join(UNIFIED_FILE).exists());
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
    let dir = tempfile::tempdir().unwrap();
    let result = replace_copies(
        &dir.path().join(UNIFIED_FILE),
        &previous,
        &target,
        || {
            Ok(Some(unified(if writes.get() == 0 {
                "first"
            } else {
                "third"
            })))
        },
        |_| {
            writes.set(writes.get() + 1);
            Ok(())
        },
        || Ok(()),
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
        let previous = CredentialCopies::read(&path, read().unwrap()).unwrap();
        let result = replace_copies(
            &path,
            &previous,
            &target,
            read,
            |raw| {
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
            },
            || Ok(()),
        );
        assert!(matches!(result, Err(Error::VerifyFailed)));
        assert_eq!(keyring.borrow().as_deref(), Some("original keyring"));
        assert_eq!(credential_file::read(&path).unwrap().as_deref(), original);
    }
}

fn unified_bundle(name: &str) -> Bundle {
    Bundle::decode(&unified(name)).unwrap()
}

fn with_file() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(MARKER), []).unwrap();
    fs::write(
        dir.path().join(UNIFIED_FILE),
        unified_bundle("first").to_json().unwrap(),
    )
    .unwrap();
    dir
}

fn missing(key: &str) -> Result<Option<String>> {
    assert_eq!(key, UNIFIED);
    Ok(None)
}

#[test]
fn file_only_round_trip_never_creates_keyring_or_modifies_legacy() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let legacy = dir.path().join(FALLBACK);
    fs::write(&legacy, "old").unwrap();
    for name in ["second", "first"] {
        let session = read_from(dir.path(), version, missing).unwrap();
        let mut target = account(name);
        target.set_unified_writer(session.writer_id().unwrap().unwrap());
        session
            .replace_in(dir.path(), version, &target, missing, |_, _| {
                panic!("unexpected keyring write")
            })
            .unwrap();
        let reopened = read_from(dir.path(), version, missing).unwrap();
        assert!(session.same_layout(&reopened));
        assert_eq!(reopened.credentials().count(), 1);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            target.to_json().unwrap()
        );
        assert_eq!(fs::read_to_string(&legacy).unwrap(), "old");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }
}

#[test]
fn matching_mirrors_allow_access_token_refresh_and_verify_both_after_restart() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let mut current = unified_bundle("first");
    current.token.access_token = "refreshed".into();
    let keyring = RefCell::new(current.to_keyring_value().unwrap());
    let get = |_: &str| Ok(Some(keyring.borrow().clone()));
    let session = read_from(dir.path(), version, get).unwrap();
    assert_eq!(
        session.bundle.as_ref().unwrap().token.access_token,
        "refreshed"
    );
    let target = unified_bundle("second");
    session
        .replace_in(dir.path(), version, &target, get, |key, value| {
            assert_eq!(key, UNIFIED);
            *keyring.borrow_mut() = value.unwrap().to_owned();
            Ok(())
        })
        .unwrap();
    assert_eq!(*keyring.borrow(), target.to_keyring_value().unwrap());
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        target.to_json().unwrap()
    );
    let reopened = read_from(dir.path(), version, get).unwrap();
    assert!(session.same_layout(&reopened));
    assert_eq!(reopened.credentials().count(), 2);
    fs::write(&path, unified_bundle("first").to_json().unwrap()).unwrap();
    assert!(matches!(
        read_from(dir.path(), version, get),
        Err(Error::CredentialConflict)
    ));
    fs::remove_file(path).unwrap();
    assert!(!session.same_layout(&read_from(dir.path(), version, get).unwrap()));
}

#[test]
fn reject_conflicting_metadata_grants_and_malformed_files_during_preflight() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let get = |_: &str| Ok(Some(unified("first")));
    let mut wrong_writer = unified_bundle("first");
    wrong_writer.set_unified_writer("other-writer");
    let mut wrong_email = unified_bundle("first");
    wrong_email.id_token_email = Some("other@example.invalid".into());
    let mut different_grant = unified_bundle("first");
    different_grant.token.refresh_token = "new-grant".into();
    for raw in [
        wrong_writer.to_json().unwrap(),
        wrong_email.to_json().unwrap(),
        different_grant.to_json().unwrap(),
        account("first").to_json().unwrap(),
        "go-keyring-base64:invalid".into(),
        "{".into(),
    ] {
        fs::write(&path, &raw).unwrap();
        assert!(matches!(
            read_from(dir.path(), version, get),
            Err(Error::CredentialConflict)
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    }
}

#[test]
fn stale_file_or_unreadable_keyring_cannot_establish_file_only_login() {
    let dir = with_file();
    assert!(matches!(
        read_from(dir.path(), version, |_| Err(Error::SecretStore(
            "locked".into()
        ))),
        Err(Error::SecretStore(_))
    ));
    fs::remove_file(dir.path().join(MARKER)).unwrap();
    assert!(matches!(
        read_from(dir.path(), version, missing),
        Err(Error::CredentialConflict)
    ));
}

#[test]
fn timeout_is_a_hint_and_never_creates_a_fallback() {
    use std::time::{Duration, SystemTime};
    let dir = with_file();
    let cache = dir.path().join("cache");
    fs::create_dir(&cache).unwrap();
    let hint = fs::File::create(cache.join("antigravity-keyring-unavailable")).unwrap();
    let mut bundle = unified_bundle("first");
    bundle.token.access_token = "keyring".into();
    let get = |_: &str| Ok(Some(bundle.to_keyring_value()?));
    let session = read_from(dir.path(), version, get).unwrap();
    assert_eq!(session.bundle.unwrap().token.access_token, "first");
    let path = dir.path().join(UNIFIED_FILE);
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        read_from(dir.path(), version, get),
        Err(Error::CredentialConflict)
    ));
    assert!(!path.exists());
    hint.set_modified(SystemTime::now() - Duration::from_secs(3601))
        .unwrap();
    assert_eq!(
        read_from(dir.path(), version, get)
            .unwrap()
            .bundle
            .unwrap()
            .token
            .access_token,
        "keyring"
    );
}

#[test]
fn new_store_after_preparation_aborts_without_touching_either_copy() {
    let dir = with_file();
    let session = read_from(dir.path(), version, missing).unwrap();
    let result = session.replace_in(
        dir.path(),
        version,
        &unified_bundle("second"),
        |_| Ok(Some(unified("first"))),
        |_, _| panic!("layout changed"),
    );
    assert!(matches!(result, Err(Error::VerifyFailed)));
    assert_eq!(
        fs::read_to_string(dir.path().join(UNIFIED_FILE)).unwrap(),
        unified_bundle("first").to_json().unwrap()
    );
}

#[test]
fn file_change_mid_write_restores_keyring_and_keeps_competing_login() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let keyring = RefCell::new(unified("first"));
    let get = |_: &str| Ok(Some(keyring.borrow().clone()));
    let session = read_from(dir.path(), version, get).unwrap();
    let competing = unified_bundle("third").to_json().unwrap();
    let result = session.replace_in(
        dir.path(),
        version,
        &unified_bundle("second"),
        get,
        |_, raw| {
            if raw == Some(&unified("second")) {
                fs::write(&path, &competing).unwrap();
            }
            *keyring.borrow_mut() = raw.unwrap().into();
            Ok(())
        },
    );
    assert!(matches!(result, Err(Error::VerifyFailed)));
    assert_eq!(*keyring.borrow(), unified("first"));
    assert_eq!(fs::read_to_string(path).unwrap(), competing);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn rollback_preserves_a_concurrent_file_login_after_write() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let previous = CredentialCopies::read(&path, None).unwrap();
    let target = CredentialCopies {
        keyring: None,
        fallback: Some(unified_bundle("second").to_json().unwrap()),
    };
    let competing = unified_bundle("third").to_json().unwrap();
    let checked = Cell::new(false);
    let result = replace_copies(
        &path,
        &previous,
        &target,
        || Ok(None),
        |_| panic!("unexpected keyring write"),
        || {
            if checked.replace(true) {
                fs::write(&path, &competing).unwrap();
                return Err(Error::VerifyFailed);
            }
            Ok(())
        },
    );
    assert!(matches!(result, Err(Error::RollbackFailed)));
    assert_eq!(fs::read_to_string(path).unwrap(), competing);
}

#[cfg(unix)]
#[test]
fn reject_linked_files_without_touching_the_destination() {
    use std::os::unix::fs::symlink;
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let other = dir.path().join("other");
    fs::rename(&path, &other).unwrap();
    for hard in [true, false] {
        if hard {
            fs::hard_link(&other, &path).unwrap();
        } else {
            symlink(&other, &path).unwrap();
        }
        assert!(matches!(
            read_from(dir.path(), version, missing),
            Err(Error::CredentialConflict)
        ));
        fs::remove_file(&path).unwrap();
    }
    assert_eq!(
        fs::read_to_string(other).unwrap(),
        unified_bundle("first").to_json().unwrap()
    );
}

#[test]
fn reopening_requires_a_stable_sign_in_even_if_all_copies_change_together() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let read = |value: &Bundle| {
        fs::write(&path, value.to_json().unwrap()).unwrap();
        read_from(dir.path(), version, |_| Ok(Some(value.to_keyring_value()?))).unwrap()
    };
    let first = read(&unified_bundle("first"));
    let mut refreshed = unified_bundle("first");
    refreshed.token.access_token = "new_access_token".into();
    assert!(first.same_sign_in(&read(&refreshed)).unwrap());
    assert!(!first.same_sign_in(&read(&unified_bundle("other"))).unwrap());
    refreshed.set_unified_writer("new-writer");
    assert!(!first.same_sign_in(&read(&refreshed)).unwrap());
}

#[test]
fn file_only_rejects_incomplete_and_non_json_data() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let mut incomplete = unified_bundle("first");
    incomplete.token.refresh_token.clear();
    for raw in [
        incomplete.to_json().unwrap().into_bytes(),
        account("first").to_json().unwrap().into_bytes(),
        vec![0xff, 0xfe],
        vec![b' '; 1024 * 1024 + 1],
    ] {
        fs::write(&path, raw).unwrap();
        assert!(matches!(
            read_from(dir.path(), version, missing),
            Err(Error::CredentialConflict)
        ));
    }
}

#[test]
fn keyring_appearing_during_file_only_switch_restores_exact_original_file() {
    let dir = with_file();
    let path = dir.path().join(UNIFIED_FILE);
    let original = format!("{}\n", unified_bundle("first").to_json().unwrap());
    fs::write(&path, &original).unwrap();
    let session = read_from(dir.path(), version, missing).unwrap();
    let get =
        |_: &str| Ok((fs::read_to_string(&path).unwrap() != original).then(|| unified("third")));
    let result = session.replace_in(
        dir.path(),
        version,
        &unified_bundle("second"),
        get,
        |_, _| panic!("unexpected keyring write"),
    );
    assert!(matches!(result, Err(Error::VerifyFailed)));
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}
