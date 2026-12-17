//! Settings and history in ~/.voxa (0700 folder, 0600 file). The Groq key lives in the OS keychain.
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const SERVICE: &str = "app.voxa.dictation";
const ACCOUNT: &str = "groq-api-key";
const MAX_STATE: usize = 8 * 1024 * 1024;

pub fn dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".voxa")
}

pub fn valid_key(k: &str) -> bool {
    (20..=200).contains(&k.len()) && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICE, ACCOUNT).map_err(|e| e.to_string())
}

pub fn read_key() -> String {
    entry().and_then(|e| e.get_password().map_err(|e| e.to_string())).unwrap_or_default()
}

pub fn write_key(k: &str) -> Result<(), String> {
    if !valid_key(k) {
        return Err("That does not look like a Groq key".into());
    }
    entry()?.set_password(k).map_err(|e| format!("Cannot save to keychain: {e}"))
}

pub fn delete_key() {
    if let Ok(e) = entry() {
        let _ = e.delete_credential();
    }
}

pub fn write_private(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("bad path")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let tmp = path.with_extension("tmp");
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(&tmp).map_err(|e| e.to_string())?;
    f.write_all(data).map_err(|e| e.to_string())?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Removes cfg.groqKey from a state document. Returns the key if there was one.
pub fn strip_key(v: &mut Value) -> Option<String> {
    v.get_mut("cfg")?.as_object_mut()?.remove("groqKey")?.as_str().map(str::to_string)
}

pub fn load_in(path: &Path, migrate: impl Fn(&str) -> bool) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let mut v: Value = serde_json::from_str(&raw).ok()?;
    // Voxa 1.x kept the key in plain text in this file: move it to the keychain, then drop it.
    if let Some(k) = strip_key(&mut v) {
        if k.is_empty() || migrate(&k) {
            let s = v.to_string();
            let _ = write_private(path, s.as_bytes());
            return Some(s);
        }
    }
    Some(v.to_string())
}

pub fn save_in(path: &Path, json: &str) -> Result<(), String> {
    if json.len() > MAX_STATE {
        return Err("state too large".into());
    }
    let mut v: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    strip_key(&mut v);
    write_private(path, v.to_string().as_bytes())
}

pub fn state_path() -> PathBuf {
    dir().join("voxa-data.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("voxa-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d.join("voxa-data.json")
    }

    #[test]
    fn save_never_writes_the_key_and_file_is_private() {
        let p = tmp("save");
        save_in(&p, r#"{"cfg":{"groqKey":"gsk_secretsecretsecret1234","lang":"vi"},"hist":[]}"#).unwrap();
        let s = fs::read_to_string(&p).unwrap();
        assert!(!s.contains("gsk_"));
        assert!(s.contains("\"lang\":\"vi\""));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::metadata(p.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn load_migrates_plaintext_key_only_when_keychain_accepts_it() {
        let p = tmp("migrate");
        write_private(&p, br#"{"cfg":{"groqKey":"gsk_secretsecretsecret1234"}}"#).unwrap();
        // keychain refused: keep the file as it was so the key is not lost
        let s = load_in(&p, |_| false).unwrap();
        assert!(!s.contains("gsk_"), "the page must never see the key");
        assert!(fs::read_to_string(&p).unwrap().contains("gsk_"));
        // keychain accepted: the file is rewritten without it
        let got = std::sync::Mutex::new(String::new());
        load_in(&p, |k| { *got.lock().unwrap() = k.to_string(); true }).unwrap();
        assert_eq!(*got.lock().unwrap(), "gsk_secretsecretsecret1234");
        assert!(!fs::read_to_string(&p).unwrap().contains("gsk_"));
    }

    #[test]
    fn key_format() {
        assert!(valid_key("gsk_abcdefghijklmnopqrstuvwxyz0123"));
        assert!(!valid_key("short"));
        assert!(!valid_key("gsk_abc\"; rm -rf ~ #xxxxxxxxxxxxxxx"));
    }
}
