//! Windows DPAPI data protection for local WARP credentials and Cloudflare tokens.

use std::{fs, io, path::Path, ptr};

use tempfile::NamedTempFile;
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::Zeroizing;

pub fn protect_bytes(plain: &[u8], entropy: &[u8]) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(plain.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "DPAPI input too large"))?,
        pbData: plain.as_ptr().cast_mut(),
    };
    let ent = CRYPT_INTEGER_BLOB {
        cbData: entropy.len() as u32,
        pbData: entropy.as_ptr().cast_mut(),
    };
    let ent_ptr = if entropy.is_empty() {
        ptr::null()
    } else {
        &raw const ent
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input, optional entropy, and output blobs remain valid for CryptProtectData.
    let ok = unsafe {
        CryptProtectData(
            &raw const input,
            ptr::null(),
            ent_ptr,
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let slice = if output.cbData == 0 || output.pbData.is_null() {
        Vec::new()
    } else {
        // SAFETY: CryptProtectData allocated pbData with cbData valid bytes.
        let data = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
        data.to_vec()
    };
    if !output.pbData.is_null() {
        // SAFETY: CryptProtectData outputs must be freed with LocalFree.
        unsafe {
            LocalFree(output.pbData.cast());
        }
    }
    Ok(slice)
}

pub fn unprotect_bytes(cipher: &[u8], entropy: &[u8]) -> io::Result<Zeroizing<Vec<u8>>> {
    if cipher.is_empty() {
        return Ok(Zeroizing::new(Vec::new()));
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(cipher.len())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "DPAPI cipher too large"))?,
        pbData: cipher.as_ptr().cast_mut(),
    };
    let ent = CRYPT_INTEGER_BLOB {
        cbData: entropy.len() as u32,
        pbData: entropy.as_ptr().cast_mut(),
    };
    let ent_ptr = if entropy.is_empty() {
        ptr::null()
    } else {
        &raw const ent
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input, optional entropy, and output blobs remain valid for CryptUnprotectData.
    let ok = unsafe {
        CryptUnprotectData(
            &raw const input,
            ptr::null_mut(),
            ent_ptr,
            ptr::null_mut(),
            ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &raw mut output,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    let mut result = Zeroizing::new(Vec::new());
    if output.cbData > 0 && !output.pbData.is_null() {
        // SAFETY: CryptUnprotectData allocated pbData with cbData valid bytes.
        let data = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
        result.extend_from_slice(data);
    }
    if !output.pbData.is_null() {
        // SAFETY: CryptUnprotectData outputs must be freed with LocalFree and cleared first.
        unsafe {
            std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
            LocalFree(output.pbData.cast());
        }
    }
    Ok(result)
}

pub fn write_protected_file(path: &Path, plain: &[u8], entropy: &[u8]) -> io::Result<()> {
    let encrypted = protect_bytes(plain, entropy)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "missing parent dir"))?;
    fs::create_dir_all(parent)?;
    let mut tmp = NamedTempFile::new_in(parent)?;
    io::Write::write_all(&mut tmp, &encrypted)?;
    io::Write::flush(&mut tmp)?;
    tmp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub fn read_protected_file(path: &Path, entropy: &[u8]) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
    if !path.is_file() {
        return Ok(None);
    }
    let cipher = fs::read(path)?;
    let plain = unprotect_bytes(&cipher, entropy)?;
    Ok(Some(plain))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_round_trip() {
        let secret = b"mirrly-warp-secret-test-payload";
        let entropy = b"MirrlyTestEntropy";
        let enc = protect_bytes(secret, entropy).expect("encrypt");
        assert_ne!(enc.as_slice(), secret);
        let dec = unprotect_bytes(&enc, entropy).expect("decrypt");
        assert_eq!(dec.as_slice(), secret);
    }
}
