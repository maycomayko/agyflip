//! 桌面端凭据文件。只在同一目录内原子替换，不通过链接读写登录信息。

use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::time::Duration;

use crate::error::{Error, Result};

const MAX_BYTES: u64 = 1024 * 1024;

fn metadata(path: &Path, directory: bool) -> Result<Option<fs::Metadata>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if (directory && !meta.is_dir()) || (!directory && !meta.is_file()) {
        return Err(Error::CredentialConflict);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // 包括 NTFS 目录联接。
        if meta.file_attributes() & 0x400 != 0 {
            return Err(Error::CredentialConflict);
        }
    }
    Ok(Some(meta))
}

pub(super) fn marker(dir: &Path, name: &str) -> Result<bool> {
    metadata(dir, true)?;
    Ok(metadata(&dir.join(name), false)?.is_some())
}

/// 超时标记只能说明客户端可能绕过钥匙串，不能单独证明已有登录。
pub(super) fn recent_timeout(dir: &Path) -> Result<bool> {
    let cache = dir.join("cache");
    metadata(&cache, true)?;
    let Some(meta) = metadata(&cache.join("antigravity-keyring-unavailable"), false)? else {
        return Ok(false);
    };
    Ok(meta.modified()?.elapsed().unwrap_or_default() < Duration::from_secs(3600))
}

pub(super) fn read(path: &Path) -> Result<Option<String>> {
    let dir = path.parent().ok_or(Error::CredentialConflict)?;
    metadata(dir, true)?;
    let Some(meta) = metadata(path, false)? else {
        return Ok(None);
    };
    if meta.len() > MAX_BYTES {
        return Err(Error::CredentialConflict);
    }
    let file = fs::File::open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let actual = file.metadata()?;
        if actual.nlink() != 1 || meta.dev() != actual.dev() || meta.ino() != actual.ino() {
            return Err(Error::CredentialConflict);
        }
    }
    let mut value = Vec::new();
    if file.take(MAX_BYTES + 1).read_to_end(&mut value)? > MAX_BYTES as usize {
        return Err(Error::CredentialConflict);
    }
    String::from_utf8(value)
        .map(Some)
        .map_err(|_| Error::CredentialConflict)
}

pub(super) fn replace(path: &Path, expected: Option<&str>, value: Option<&str>) -> Result<()> {
    let dir = path.parent().ok_or(Error::CredentialConflict)?;
    metadata(dir, true)?;
    let Some(value) = value else {
        if read(path)?.as_deref() != expected {
            return Err(Error::VerifyFailed);
        }
        if expected.is_some() {
            fs::remove_file(path)?;
        }
        return Ok(());
    };
    if expected.is_none() {
        fs::create_dir_all(dir)?;
    }
    let mut nonce = [0; 8];
    getrandom::fill(&mut nonce).map_err(|err| Error::Invalid(err.to_string()))?;
    let tmp = dir.join(format!(".agyflip-{:016x}.tmp", u64::from_ne_bytes(nonce)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    let result = (|| -> Result<()> {
        file.write_all(value.as_bytes())?;
        file.sync_all()?;
        drop(file);
        if read(path)?.as_deref() != expected {
            return Err(Error::VerifyFailed);
        }
        #[cfg(windows)]
        if expected.is_some() {
            return replace_windows(&tmp, path);
        }
        fs::rename(&tmp, path)?;
        Ok(())
    })();
    result.inspect_err(|_| {
        let _ = fs::remove_file(&tmp);
    })
}

#[cfg(windows)]
fn replace_windows(tmp: &Path, path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::ReplaceFileW;
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let dest = wide(path);
    let source = wide(tmp);
    // SAFETY: 两个路径均以 NUL 结尾且在调用期间有效。保留原文件的 ACL，不忽略合并失败。
    let ok = unsafe {
        ReplaceFileW(
            dest.as_ptr(),
            source.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null(),
            std::ptr::null(),
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}
