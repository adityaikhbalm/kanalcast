use crate::error::Result;
#[cfg(target_os = "windows")]
use crate::error::KanalCastError;

/// Encrypts a short-lived local secret file payload using Windows DPAPI (`KCDPAPI1:` envelope)
/// on Windows, or returns raw UTF-8 bytes (written with `0600` permissions) on Unix.
pub(crate) fn seal_local_text(raw: &str) -> Result<Vec<u8>> {
    #[cfg(target_os = "windows")]
    {
        use base64::Engine;
        let encrypted = win_dpapi::protect(raw.as_bytes())?;
        let envelope = format!(
            "KCDPAPI1:{}",
            base64::engine::general_purpose::STANDARD.encode(encrypted)
        );
        Ok(envelope.into_bytes())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(raw.as_bytes().to_vec())
    }
}

/// Decrypts a `KCDPAPI1:` envelope on Windows, transparently falling back to plaintext for legacy files.
pub(crate) fn open_local_text(raw: &str) -> Result<String> {
    #[cfg(target_os = "windows")]
    {
        if let Some(b64) = raw.trim().strip_prefix("KCDPAPI1:") {
            use base64::Engine;
            let cipher = base64::engine::general_purpose::STANDARD
                .decode(b64.trim())
                .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI payload base64: {e}")))?;
            let plain = win_dpapi::unprotect(&cipher)?;
            return String::from_utf8(plain)
                .map_err(|e| KanalCastError::Crypto(format!("Invalid DPAPI payload UTF-8: {e}")));
        }
    }
    Ok(raw.to_string())
}

#[cfg(target_os = "windows")]
pub(super) mod win_dpapi {
    use crate::error::{KanalCastError, Result};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };
    use zeroize::Zeroize;

    pub fn protect(plaintext: &[u8]) -> Result<Vec<u8>> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(plaintext.len())
                .map_err(|_| KanalCastError::Crypto("Secret vault too large for DPAPI.".into()))?,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &in_blob,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pbData.is_null() {
            return Err(KanalCastError::Crypto(
                "Windows DPAPI CryptProtectData failed.".into(),
            ));
        }
        struct DpapiBlobGuard {
            ptr: *mut u8,
            len: usize,
        }
        impl Drop for DpapiBlobGuard {
            fn drop(&mut self) {
                if !self.ptr.is_null() {
                    // SAFETY: `ptr`/`len` were allocated by Win32 DPAPI (`LocalAlloc`) and have
                    // not yet been freed.
                    unsafe {
                        std::slice::from_raw_parts_mut(self.ptr, self.len).zeroize();
                        LocalFree(self.ptr as _);
                    }
                }
            }
        }
        let guard = DpapiBlobGuard {
            ptr: out_blob.pbData,
            len: out_blob.cbData as usize,
        };
        let bytes = unsafe { std::slice::from_raw_parts(guard.ptr, guard.len).to_vec() };
        drop(guard);
        Ok(bytes)
    }

    pub fn unprotect(ciphertext: &[u8]) -> Result<Vec<u8>> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(ciphertext.len())
                .map_err(|_| KanalCastError::Crypto("Encrypted vault too large for DPAPI.".into()))?,
            pbData: ciphertext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &in_blob,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if ok == 0 || out_blob.pbData.is_null() {
            return Err(KanalCastError::Crypto(
                "Windows DPAPI CryptUnprotectData failed.".into(),
            ));
        }
        struct DpapiBlobGuard {
            ptr: *mut u8,
            len: usize,
        }
        impl Drop for DpapiBlobGuard {
            fn drop(&mut self) {
                if !self.ptr.is_null() {
                    // SAFETY: `ptr`/`len` were allocated by Win32 DPAPI (`LocalAlloc`) and have
                    // not yet been freed.
                    unsafe {
                        std::slice::from_raw_parts_mut(self.ptr, self.len).zeroize();
                        LocalFree(self.ptr as _);
                    }
                }
            }
        }
        let guard = DpapiBlobGuard {
            ptr: out_blob.pbData,
            len: out_blob.cbData as usize,
        };
        let bytes = unsafe { std::slice::from_raw_parts(guard.ptr, guard.len).to_vec() };
        drop(guard);
        Ok(bytes)
    }
}

