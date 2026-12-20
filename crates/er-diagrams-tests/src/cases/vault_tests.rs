use super::*;

#[test]
fn legacy_profiles_default_to_certificate_validation_and_choice_is_saved() {
    let mut profile = Profile::default();
    let mut legacy = serde_json::to_value(&profile).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("trust_server_certificate");
    legacy.as_object_mut().unwrap().remove("databases");
    let old: Profile = serde_json::from_value(legacy).unwrap();
    assert!(!old.trust_server_certificate);
    assert!(old.databases.is_empty());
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
