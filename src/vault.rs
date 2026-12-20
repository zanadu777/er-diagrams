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
pub struct Profile {
    pub name: String,
    pub host: String,
    pub port: String,
    pub database: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub namespace: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub databases: Vec<String>,
    pub username: String,
    pub password: String,
    pub windows_auth: bool,
    pub ca_file: String,
    #[serde(default)]
    pub trust_server_certificate: bool,
    #[serde(default)]
    #[zeroize(skip)]
    pub dbms: crate::diagram::models::Dbms,
    #[serde(default)]
    #[zeroize(skip)]
    pub ssl_mode: crate::diagram::models::PgSslMode,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: String::new(),
            host: String::new(),
            port: "1433".into(),
            database: String::new(),
            namespace: String::new(),
            databases: Vec::new(),
            username: String::new(),
            password: String::new(),
            windows_auth: true,
            ca_file: String::new(),
            trust_server_certificate: false,
            dbms: crate::diagram::models::Dbms::default(),
            ssl_mode: crate::diagram::models::PgSslMode::default(),
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct VaultFile {
    pub version: u8,
    pub salt: String,
    pub nonce: String,
    pub ciphertext: String,
    pub auto_key: Option<String>,
}

pub struct Vault {
    pub salt: [u8; 16],
    pub key: zeroize::Zeroizing<[u8; 32]>,
    pub auto_key: Option<Vec<u8>>,
    pub profiles: Vec<Profile>,
}

pub fn decode(value: &str) -> Result<Vec<u8>, String> {
    STANDARD
        .decode(value)
        .map_err(|_| "Invalid vault encoding.".into())
}

pub fn read(path: &Path) -> Result<VaultFile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: VaultFile =
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid vault: {e}"))?;
    if file.version != 1 {
        return Err("Unsupported vault version.".into());
    }
    Ok(file)
}

pub fn derive(password: &str, salt: &[u8; 16]) -> Result<zeroize::Zeroizing<[u8; 32]>, String> {
    let mut key = zeroize::Zeroizing::new([0; 32]);
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| format!("Invalid vault key parameters: {e}"))?;
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, key.as_mut())
        .map_err(|e| format!("Could not derive vault key: {e}"))?;
    Ok(key)
}

impl Vault {
    pub fn auto_is_enabled(path: &Path) -> Result<bool, String> {
        Ok(read(path)?.auto_key.is_some())
    }
    pub fn create(password: &str) -> Result<Self, String> {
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

    pub fn unlock(path: &Path, password: Option<&str>) -> Result<Self, String> {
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

    pub fn auto_enabled(&self) -> bool {
        self.auto_key.is_some()
    }

    pub fn set_auto(&mut self, enabled: bool) -> Result<(), String> {
        self.auto_key = if enabled {
            Some(protect(self.key.as_ref())?)
        } else {
            None
        };
        Ok(())
    }

    pub fn save_auto(&mut self, path: &Path, enabled: bool) -> Result<(), String> {
        let previous = self.auto_key.clone();
        self.set_auto(enabled)?;
        if let Err(error) = self.save(path) {
            self.auto_key = previous;
            return Err(error);
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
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
pub fn windows_protect(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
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
pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    windows_protect(data, true)
}
#[cfg(windows)]
pub fn unprotect(data: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    Ok(zeroize::Zeroizing::new(windows_protect(data, false)?))
}
#[cfg(not(windows))]
pub fn protect(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("Automatic unlock is only available on Windows.".into())
}
#[cfg(not(windows))]
pub fn unprotect(_: &[u8]) -> Result<zeroize::Zeroizing<Vec<u8>>, String> {
    Err("Automatic unlock is only available on Windows.".into())
}
