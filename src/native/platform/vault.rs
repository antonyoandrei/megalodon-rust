use super::linux::data_dir;
use chacha20poly1305::{
    XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};

const PREFIX: &[u8] = b"MG1";
const NONCE_LEN: usize = 24;
const INVALID: &str = "No se pudo validar la credencial guardada.";
const RANDOM_ERROR: &str = "No se pudo generar una clave segura.";

// The key stays in Secret Service. No disk fallback or silent
// overwrite on a failed lookup. Only consult the OS on first use per process.
#[cfg(not(test))]
fn cipher(create: bool) -> Result<XChaCha20Poly1305, String> {
    use std::sync::Mutex;
    static KEY: Mutex<Option<XChaCha20Poly1305>> = Mutex::new(None);
    let mut guard = KEY.lock().map_err(|_| INVALID)?;
    if let Some(value) = &*guard {
        return Ok(value.clone());
    }
    let value = system_cipher(create)?;
    *guard = Some(value.clone());
    Ok(value)
}

fn system_cipher(create: bool) -> Result<XChaCha20Poly1305, String> {
    use sha2::{Digest, Sha256};
    let unavailable =
        "No se pudo acceder al llavero del sistema. Desbloquéalo para guardar o abrir conexiones.";
    let account = format!(
        "{:x}",
        Sha256::digest(data_dir().as_os_str().as_encoded_bytes())
    );
    let entry = keyring::Entry::new("Megalodon", &account).map_err(|_| unavailable)?;
    let key = match entry.get_secret() {
        Ok(key) => key,
        Err(keyring::Error::NoEntry) if create => {
            let mut key = vec![0u8; 32];
            getrandom::fill(&mut key).map_err(|_| RANDOM_ERROR)?;
            entry.set_secret(&key).map_err(|_| unavailable)?;
            key
        }
        _ => return Err(unavailable.into()),
    };
    XChaCha20Poly1305::new_from_slice(&key).map_err(|_| INVALID.into())
}

#[cfg(test)]
fn cipher(_: bool) -> Result<XChaCha20Poly1305, String> {
    // Unit tests never touch personal keychains.
    static KEY: std::sync::OnceLock<XChaCha20Poly1305> = std::sync::OnceLock::new();
    Ok(KEY
        .get_or_init(|| {
            let mut key = [0; 32];
            getrandom::fill(&mut key).unwrap();
            XChaCha20Poly1305::new((&key).into())
        })
        .clone())
}

pub(crate) fn protect(bytes: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    if decrypt {
        let payload = bytes.strip_prefix(PREFIX).ok_or(INVALID)?;
        let (nonce, ciphertext) = payload.split_at_checked(NONCE_LEN).ok_or(INVALID)?;
        return cipher(false)?
            .decrypt(XNonce::from_slice(nonce), ciphertext)
            .map_err(|_| INVALID.into());
    }
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::fill(&mut nonce).map_err(|_| RANDOM_ERROR)?;
    let encrypted = cipher(true)?
        .encrypt((&nonce).into(), bytes)
        .map_err(|_| INVALID)?;
    Ok([PREFIX, &nonce, &encrypted].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires an isolated session bus and unlocked test keyring"]
    fn linux_keyring_roundtrip() {
        assert_eq!(
            std::env::var("MEGALODON_TEST_KEYRING").as_deref(),
            Ok("isolated")
        );
        assert!(std::env::var_os("MEGALODON_DATA_DIR").is_some());
        let mut nonce = [0; NONCE_LEN];
        getrandom::fill(&mut nonce).unwrap();
        let blob = system_cipher(true)
            .unwrap()
            .encrypt((&nonce).into(), b"test".as_slice())
            .unwrap();
        let bytes = system_cipher(false)
            .unwrap()
            .decrypt((&nonce).into(), blob.as_slice())
            .unwrap();
        assert_eq!(bytes, b"test");
    }

    #[test]
    fn secrets_are_randomized_and_authenticated() {
        let mut first = protect(b"sample", false).unwrap();
        assert_ne!(first, protect(b"sample", false).unwrap());
        assert!(protect(&first[..8], true).is_err());
        *first.last_mut().unwrap() ^= 1;
        assert!(protect(&first, true).is_err());
        assert!(protect(b"unprotected", true).is_err());
    }
}
