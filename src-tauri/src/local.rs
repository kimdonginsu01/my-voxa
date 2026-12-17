//! Local whisper.cpp fallback: a fixed binary with fixed arguments, never a shell command.
use std::path::Path;
use std::process::Command;

pub fn check(bin: &Path, model: &Path) -> Result<(), String> {
    let name_ok = bin.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_lowercase().contains("whisper"));
    if !bin.is_absolute() || !name_ok {
        return Err("Local binary must be an absolute path to whisper-cli".into());
    }
    if !model.is_absolute() || model.extension().and_then(|e| e.to_str()) != Some("bin") {
        return Err("Local model must be an absolute path to a ggml .bin file".into());
    }
    if !bin.is_file() {
        return Err(format!("whisper-cli not found at {}", bin.display()));
    }
    if !model.is_file() {
        return Err(format!("Model not found at {}", model.display()));
    }
    Ok(())
}

pub fn clean_lang(lang: &str) -> &str {
    let ok = lang == "auto" || (lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()));
    if ok { lang } else { "auto" }
}

pub fn transcribe(bin: &Path, model: &Path, wav: &Path, lang: &str) -> Result<String, String> {
    check(bin, model)?;
    let out = Command::new(bin)
        .args(["-m"]).arg(model)
        .args(["-f"]).arg(wav)
        .args(["-nt", "-np", "-l", clean_lang(lang)])
        .output()
        .map_err(|e| format!("Cannot run whisper-cli: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() && !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.chars().rev().take(200).collect::<String>().chars().rev().collect());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_non_whisper_binaries_and_relative_paths() {
        let m = Path::new("/tmp/x.bin");
        assert!(check(Path::new("/bin/sh"), m).unwrap_err().contains("whisper-cli"));
        assert!(check(Path::new("whisper-cli"), m).unwrap_err().contains("absolute"));
        assert!(check(Path::new("/opt/homebrew/bin/whisper-cli"), Path::new("/etc/passwd")).unwrap_err().contains(".bin"));
    }

    #[test]
    fn language_is_sanitized() {
        assert_eq!(clean_lang("vi"), "vi");
        assert_eq!(clean_lang("auto"), "auto");
        assert_eq!(clean_lang("vi; rm -rf /"), "auto");
        assert_eq!(clean_lang("VI"), "auto");
    }
}
