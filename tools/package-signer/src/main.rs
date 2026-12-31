use std::{env, fs, fs::File, path::Path};

use minisign::SecretKeyBox;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().collect();
    if args.len() != 5 || args[1] != "sign" {
        return Err("Usage: package-signer sign <key> <file> <signature>".into());
    }

    let key_text = fs::read_to_string(&args[2])?;
    let key = SecretKeyBox::from_string(key_text.trim())?.into_unencrypted_secret_key()?;
    let signature = minisign::sign(None, &key, File::open(Path::new(&args[3]))?, None, None)?;
    fs::write(&args[4], signature.into_string())?;
    Ok(())
}
