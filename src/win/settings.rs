//! What is kept on this PC. Addresses and keys go in Windows Credential Manager, which encrypts them for your
//! Windows account; nothing is written to a file.
use super::wide;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::Security::Credentials::*;
use windows_sys::Win32::System::Registry::*;

pub const STOCKPULSE: &str = "Horizon/StockPulse";
pub const FLOW_STATE: &str = "Horizon/Flow State";

const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const NAME: &str = "Horizon";

pub struct Connection {
    pub address: String,
    pub key: String,
}

pub fn load(target: &str) -> Option<Connection> {
    unsafe {
        let mut found: *mut CREDENTIALW = null_mut();
        if CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) == 0 {
            return None;
        }
        let saved = &*found;
        let address = if saved.UserName.is_null() {
            String::new()
        } else {
            let length = (0..).take_while(|&i| *saved.UserName.add(i) != 0).count();
            String::from_utf16_lossy(std::slice::from_raw_parts(saved.UserName, length))
        };
        let key = if saved.CredentialBlob.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(saved.CredentialBlob, saved.CredentialBlobSize as usize).to_vec()
        };
        CredFree(found.cast());
        Some(Connection { address, key: String::from_utf8(key).ok()? })
    }
}

pub fn save(target: &str, connection: &Connection) -> bool {
    let (mut target, mut address, mut key) = (wide(target), wide(&connection.address), connection.key.clone().into_bytes());
    unsafe {
        let mut credential: CREDENTIALW = std::mem::zeroed();
        credential.Type = CRED_TYPE_GENERIC;
        credential.TargetName = target.as_mut_ptr();
        credential.UserName = address.as_mut_ptr();
        credential.CredentialBlob = key.as_mut_ptr();
        credential.CredentialBlobSize = key.len() as u32;
        credential.Persist = CRED_PERSIST_LOCAL_MACHINE; // stays on this PC, never roams
        CredWriteW(&credential, 0) != 0
    }
}

pub fn remove(target: &str) {
    unsafe { CredDeleteW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0) };
}

pub fn starts_with_windows() -> bool {
    let mut size = 0;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) == ERROR_SUCCESS }
}

pub fn set_starts_with_windows(on: bool) {
    let Ok(program) = std::env::current_exe() else { return };
    unsafe {
        if on {
            let command = wide(&format!("\"{}\"", program.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr(), REG_SZ, command.as_ptr().cast(), (command.len() * 2) as u32);
        } else {
            let mut key: HKEY = null_mut();
            if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), 0, KEY_SET_VALUE, &mut key) == ERROR_SUCCESS {
                RegDeleteValueW(key, wide(NAME).as_ptr());
                RegCloseKey(key);
            }
        }
    }
}
