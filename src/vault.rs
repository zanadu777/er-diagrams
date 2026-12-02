use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, OsRng, rand_core::RngCore},
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::{io::Write, path::Path};
use zeroize::{Zeroize, ZeroizeOnDrop};

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub(crate) struct Profile {
    pub(crate) name: String,
    pub(crate) host: String,
    pub(crate) port: String,
    pub(crate) database: String,
    pub(crate) username: String,
    pub(crate) password: String,
    pub(crate) windows_auth: bool,
    pub(crate) ca_file: String,
    #[serde(default)]
    pub(crate) trust_server_certificate: bool,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            port: "1433".into(),
            database: String::new(),
            username: String::new(),
            password: String::new(),
            windows_auth: true,
            ca_file: String::new(),
            trust_server_certificate: false,
        }
    }
}
#[derive(Serialize, Deserialize)]
struct VaultFile {
    version: u8,
    salt: String,
    nonce: String,
    ciphertext: String,
    auto_key: Option<String>,
}

pub(crate) struct Vault {
    salt: [u8; 16],
    key: zeroize::Zeroizing<[u8; 32]>,
    auto_key: Option<Vec<u8>>,
    pub(crate) profiles: Vec<Profile>,
}

fn decode(value: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(value)
        .map_err(|_| "Invalid vault encoding.".into())
}

fn read(path: &Path) -> Result<VaultFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: VaultFile =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid vault: {e}"))?;
    if file.version != 1 {
        return Err("Unsupported vault version.".into());
    }
    Ok(file)
}

fn derive(password: &str, salt: &[u8; 16]) -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
    let mut key = zeroize::Zeroizing::new([0; 32]);
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| format!("Invalid vault key parameters: {e}"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| format!("Could not derive vault key: {e}"))?;
    Ok(key)
}

impl Vault {
    pub(crate) fn auto_is_enabled(path: &Path) -> Result<bool, String> {
        Ok(read(path)?.auto_key.is_some())
    }
    pub(crate) fn create(password: &str) -> Result<Self, String> {
        if password.is_empty() {
            return Err("The master password cannot be empty.".into());
        }
        let mut salt = [0; 16];
        OsRng.fill_bytes(&mut salt);
        Ok(Self {
            salt,
            key: derive(password, &salt)?,
            auto_key: None,
            profiles: Vec::new(),
        })
    }

    pub(crate) fn unlock(path: &Path, password: Option<&str>) -> Result<Self, String> {
        let file = read(path)?;
        let salt: [u8; 16] = decode(&file.salt)?
            .try_into()
            .map_err(|_| "Invalid vault salt.")?;
        let auto_key = file.auto_key.as_deref().map(decode).transpose()?;
        let key = match password {
            Some(password) => derive(password, &salt)?,
            None => {
                let protected = auto_key
                    .as_ref()
                    .ok_or("Automatic unlock is not enabled.")?;
                let key = unprotect(protected)?;
                zeroize::Zeroizing::new(
                    key.as_slice()
                        .try_into()
                        .map_err(|_| "Invalid protected vault key.")?,
                )
            }
        };
        let nonce = decode(&file.nonce)?;
        if nonce.len() != 12 {
            return Err("Invalid vault nonce.".into());
        }
        let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|_| "Invalid vault key.")?;
        let plaintext = zeroize::Zeroizing::new(
            cipher
                .decrypt(
                    Nonce::from_slice(&nonce),
                    decode(&file.ciphertext)?.as_slice(),
                )
                .map_err(|_| "Incorrect master password or damaged vault.")?,
        );
        let profiles = serde_json::from_slice(&plaintext).map_err(|_| "Invalid vault contents.")?;
        Ok(Self {
            salt,
            key,
            auto_key,
            profiles,
        })
    }

    pub(crate) fn auto_enabled(&self) -> bool {
        self.auto_key.is_some()
    }

    pub(crate) fn set_auto(&mut self, enabled: bool) -> Result<(), String> {
        self.auto_key = if enabled {
            Some(protect(self.key.as_ref())?)
        } else {
            None
        };
        Ok(())
    }

    pub(crate) fn save_auto(&mut self, path: &Path, enabled: bool) -> Result<(), String> {
        let previous = self.auto_key.clone();
        self.set_auto(enabled)?;
        if let Err(error) = self.save(path) {
            self.auto_key = previous;
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), String> {
        let mut nonce = [0; 12];
        OsRng.fill_bytes(&mut nonce);
        let plaintext =
            zeroize::Zeroizing::new(serde_json::to_vec(&self.profiles).map_err(|e| e.to_string())?);
        let cipher =
            Aes256Gcm::new_from_slice(self.key.as_ref()).map_err(|_| "Invalid vault key.")?;
        let ciphertext = cipher
            .encrypt(Nonce::from_slice(&nonce), plaintext.as_slice())
            .map_err(|_| "Could not encrypt vault.")?;
        let file = VaultFile {
            version: 1,
            salt: STANDARD.encode(self.salt),
            nonce: STANDARD.encode(nonce),
            ciphertext: STANDARD.encode(ciphertext),
            auto_key: self.auto_key.as_ref().map(|key| STANDARD.encode(key)),
        };
        let parent = path.parent().ok_or("Invalid vault path.")?;
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)
            .map_err(|e| format!("Could not create vault file: {e}"))?;
        serde_json::to_writer(&mut temp, &file)
            .map_err(|e| format!("Could not write vault: {e}"))?;
        temp.flush()
            .map_err(|e| format!("Could not flush vault: {e}"))?;
        temp.persist(path)
            .map_err(|e| format!("Could not save vault: {}", e.error))?;
        Ok(())
    }
}

#[cfg(windows)]
fn windows_protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "Protected data is too large.")?,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // DPAPI allocates the result with LocalAlloc; release it after copying.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(format!(
                "Windows credential protection failed: {}",
                std::io::Error::last_os_error()
            ));
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize).zeroize();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}

#[cfg(windows)]
fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    windows_protect(data, true)
}
#[cfg(windows)]
fn unprotect(data: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    Ok(zeroize::Zeroizing::new(windows_protect(data, false)?))
}
#[cfg(not(windows))]
fn protect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("Automatic unlock is only available on Windows.".into())
}
#[cfg(not(windows))]
fn unprotect(_: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    Err("Automatic unlock is only available on Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_profiles_default_to_certificate_validation_and_choice_is_saved() {
        let mut profile = Profile::default();
        let mut legacy = serde_json::to_value(&profile).unwrap();
        legacy
            .as_object_mut()
            .unwrap()
            .remove("trust_server_certificate");
        let old: Profile = serde_json::from_value(legacy).unwrap();
        assert!(!old.trust_server_certificate);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        profile.trust_server_certificate = true;
        let mut vault = Vault::create("a sufficiently long password").unwrap();
        vault.profiles.push(profile);
        vault.save(&path).unwrap();
        let restored = Vault::unlock(&path, Some("a sufficiently long password")).unwrap();
        assert!(restored.profiles[0].trust_server_certificate);
    }

    #[test]
    fn vault_encrypts_authenticates_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut vault = Vault::create("a sufficiently long master password").unwrap();
        let mut profile = Profile::default();
        profile.password = "sensitive password".into();
        profile.name = "example".into();
        vault.profiles.push(profile);
        vault.save(&path).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("sensitive password")
        );
        assert!(Vault::unlock(&path, Some("wrong")).is_err());
        assert!(Vault::unlock(&path, None).is_err());
        assert_eq!(
            Vault::unlock(&path, Some("a sufficiently long master password"))
                .unwrap()
                .profiles[0]
                .password,
            "sensitive password"
        );
        let mut file = read(&path).unwrap();
        let mut ciphertext = decode(&file.ciphertext).unwrap();
        ciphertext[0] ^= 1;
        file.ciphertext = STANDARD.encode(ciphertext);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        assert!(Vault::unlock(&path, Some("a sufficiently long master password")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn automatic_unlock_can_be_enabled_and_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vault");
        let mut vault = Vault::create("another long master password").unwrap();
        vault.save(&path).unwrap();
        vault.save_auto(&path, true).unwrap();
        assert!(Vault::auto_is_enabled(&path).unwrap());
        let mut restored = Vault::unlock(&path, None).unwrap();
        let invalid_path = dir
            .path()
            .join("missing_parent")
            .join("occupied")
            .join("vault");
        std::fs::create_dir_all(invalid_path.parent().unwrap().parent().unwrap()).unwrap();
        std::fs::write(invalid_path.parent().unwrap(), b"not a directory").unwrap();
        assert!(restored.save_auto(&invalid_path, false).is_err());
        assert!(restored.auto_enabled());
        restored.save_auto(&path, false).unwrap();
        assert!(!Vault::auto_is_enabled(&path).unwrap());
        assert!(Vault::unlock(&path, None).is_err());
        assert!(Vault::unlock(&path, Some("another long master password")).is_ok());
    }
}
