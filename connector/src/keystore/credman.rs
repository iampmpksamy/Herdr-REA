//! Windows: Credential Manager generic credentials, TargetName
//! 'herdr-rea-connector/<hub_id>/<home_tag>/<slot>', persisted for the local machine and readable
//! only by this user. Built and tested on the windows-latest runner (S17); kept minimal.

#![allow(unsafe_code)]

use super::Secret;
use anyhow::{Result, bail};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};
use zeroize::Zeroizing;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn put(target: &str, secret: &[u8]) -> Result<()> {
    if secret.len() > 2560 {
        bail!("secret too large for Credential Manager");
    }
    let mut name = wide(target);
    let mut user = wide(super::CREDMAN_USER_NAME);
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: name.as_mut_ptr(),
        CredentialBlobSize: secret.len() as u32,
        CredentialBlob: secret.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: user.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: every pointer in `cred` points into a buffer that outlives the call; CredWriteW
    // copies what it needs.
    let ok = unsafe { CredWriteW(&cred, 0) };
    if ok == 0 {
        bail!("no_secure_store: CredWriteW failed ({})", unsafe { GetLastError() });
    }
    Ok(())
}

pub fn get(target: &str) -> Result<Option<Secret>> {
    let name = wide(target);
    let mut p: *mut CREDENTIALW = null_mut();
    // SAFETY: `name` is NUL-terminated; on success `p` points to a block we free with CredFree.
    let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err == ERROR_NOT_FOUND {
            return Ok(None);
        }
        bail!("no_secure_store: CredReadW failed ({err})");
    }
    // SAFETY: CredReadW succeeded, so `p` is valid and its blob holds CredentialBlobSize bytes.
    let bytes = unsafe {
        let c = &*p;
        let v = if c.CredentialBlob.is_null() { Vec::new() } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
        CredFree(p as *const core::ffi::c_void);
        v
    };
    Ok(Some(Zeroizing::new(bytes)))
}

pub fn delete(target: &str) -> Result<()> {
    let name = wide(target);
    // SAFETY: `name` is NUL-terminated.
    let ok = unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok == 0 {
        let err = unsafe { GetLastError() };
        if err != ERROR_NOT_FOUND {
            bail!("CredDeleteW failed ({err})");
        }
    }
    Ok(())
}
