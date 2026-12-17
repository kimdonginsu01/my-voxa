//! Groq calls. Only the Rust side ever holds the API key: it is never sent to the page
//! and never placed on a command line.
use reqwest::multipart::{Form, Part};
use reqwest::{Client, Response, StatusCode};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

pub const API: &str = "https://api.groq.com/openai/v1";
/// Each model has its own daily request quota on Groq, so running out on one still leaves the other.
pub const STT_MODELS: [&str; 2] = ["whisper-large-v3", "whisper-large-v3-turbo"];
pub const MAX_AUDIO: usize = 25 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Quota {
    pub remaining: Option<u64>,
    pub limit: Option<u64>,
}

pub type Quotas = BTreeMap<String, Quota>;

#[derive(Debug, Serialize)]
pub struct Stt {
    pub text: String,
    pub model: String,
    pub quota: Quotas,
}

#[derive(Debug)]
pub struct GroqError {
    /// NOKEY, BAD, NET, QUOTA or HTTP
    pub code: &'static str,
    pub message: String,
    pub quota: Quotas,
}

impl GroqError {
    fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self { code, message: message.into(), quota: Quotas::new() }
    }
}

fn quota_of(res: &Response) -> Quota {
    let num = |h: &str| res.headers().get(h).and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok());
    Quota { remaining: num("x-ratelimit-remaining-requests"), limit: num("x-ratelimit-limit-requests") }
}

async fn error_text(res: Response) -> String {
    let status = res.status();
    let body = res.text().await.unwrap_or_default();
    serde_json::from_str::<Value>(&body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| if body.is_empty() { format!("HTTP {}", status.as_u16()) } else { body })
}

/// Model order: the preferred one first, then the rest of STT_MODELS.
pub fn model_order(preferred: &str) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = STT_MODELS.iter().copied().filter(|m| *m == preferred).collect();
    v.extend(STT_MODELS.iter().copied().filter(|m| *m != preferred));
    v
}

pub async fn transcribe(
    client: &Client,
    base: &str,
    key: &str,
    wav: &[u8],
    lang: &str,
    prompt: &str,
    model: &str,
) -> Result<Stt, GroqError> {
    if key.is_empty() {
        return Err(GroqError::new("NOKEY", "Add a Groq key in Settings"));
    }
    if wav.len() < 44 || wav.len() > MAX_AUDIO {
        return Err(GroqError::new("BAD", "Recording is empty or too large"));
    }
    let mut quota = Quotas::new();
    let mut last = None;
    for m in model_order(model) {
        let mut form = Form::new().text("model", m).text("response_format", "text");
        if !lang.is_empty() && lang != "auto" {
            form = form.text("language", lang.to_string());
        }
        if !prompt.is_empty() {
            form = form.text("prompt", prompt.to_string());
        }
        let part = Part::bytes(wav.to_vec()).file_name("rec.wav").mime_str("audio/wav").expect("static mime");
        form = form.part("file", part);
        let res = client
            .post(format!("{base}/audio/transcriptions"))
            .bearer_auth(key)
            .multipart(form)
            .timeout(Duration::from_secs(60))
            .send()
            .await
            .map_err(|e| GroqError::new("NET", format!("Cannot reach Groq: {e}")))?;
        quota.insert(m.to_string(), quota_of(&res));
        match res.status() {
            s if s.is_success() => {
                let text = res.text().await.map_err(|e| GroqError::new("NET", e.to_string()))?;
                return Ok(Stt { text: text.trim().to_string(), model: m.to_string(), quota });
            }
            StatusCode::TOO_MANY_REQUESTS => {
                last = Some(format!("{m} limit reached: {}", error_text(res).await));
            }
            StatusCode::UNAUTHORIZED => {
                let mut e = GroqError::new("NOKEY", "Groq rejected the API key");
                e.quota = quota;
                return Err(e);
            }
            s => {
                let msg: String = error_text(res).await.chars().take(200).collect();
                let mut e = GroqError::new("HTTP", format!("Groq error {}: {msg}", s.as_u16()));
                e.quota = quota;
                return Err(e);
            }
        }
    }
    let mut e = GroqError::new("QUOTA", last.unwrap_or_else(|| "Groq limit reached".into()));
    e.quota = quota;
    Err(e)
}

pub async fn chat(client: &Client, base: &str, key: &str, prompt: &str, big: bool) -> Result<String, GroqError> {
    if key.is_empty() {
        return Err(GroqError::new("NOKEY", "No Groq key"));
    }
    let body = json!({
        "model": if big { "openai/gpt-oss-120b" } else { "openai/gpt-oss-20b" },
        "temperature": 0.2,
        "reasoning_effort": "low",
        "max_completion_tokens": 2000,
        "messages": [{ "role": "user", "content": prompt }]
    });
    let res = client
        .post(format!("{base}/chat/completions"))
        .bearer_auth(key)
        .json(&body)
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| GroqError::new("NET", format!("Cannot reach Groq: {e}")))?;
    if !res.status().is_success() {
        let code = if res.status() == StatusCode::TOO_MANY_REQUESTS { "QUOTA" } else { "HTTP" };
        return Err(GroqError::new(code, error_text(res).await));
    }
    let v: Value = res.json().await.map_err(|e| GroqError::new("HTTP", e.to_string()))?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GroqError::new("HTTP", "empty reply"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Tiny HTTP server: answers each request with the next canned (status, remaining, body)
    /// and records which model each request asked for.
    async fn mock(replies: Vec<(u16, u64, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        tokio::spawn(async move {
            for (status, remaining, body) in replies {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 65536];
                loop {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    let s = String::from_utf8_lossy(&buf);
                    if let Some(h) = s.find("\r\n\r\n") {
                        let len = s[..h]
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                            .unwrap_or(0);
                        if buf.len() >= h + 4 + len {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                let s = String::from_utf8_lossy(&buf);
                let model = s.split("name=\"model\"\r\n\r\n").nth(1).and_then(|r| r.split("\r\n").next()).unwrap_or("").to_string();
                seen2.lock().unwrap().push(model);
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nx-ratelimit-remaining-requests: {remaining}\r\nx-ratelimit-limit-requests: 100\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                sock.write_all(resp.as_bytes()).await.unwrap();
            }
        });
        (format!("http://{addr}"), seen)
    }

    fn wav() -> Vec<u8> {
        crate::audio::encode_wav(&[0i16; 1600])
    }

    #[tokio::test]
    async fn falls_back_to_turbo_when_large_v3_hits_its_limit() {
        let (base, seen) = mock(vec![(429, 0, r#"{"error":{"message":"rate limit"}}"#), (200, 57, "xin chào")]).await;
        let r = transcribe(&Client::new(), &base, "k", &wav(), "vi", "", "whisper-large-v3").await.unwrap();
        assert_eq!(r.text, "xin chào");
        assert_eq!(r.model, "whisper-large-v3-turbo");
        assert_eq!(*seen.lock().unwrap(), vec!["whisper-large-v3", "whisper-large-v3-turbo"]);
        assert_eq!(r.quota["whisper-large-v3"].remaining, Some(0));
        assert_eq!(r.quota["whisper-large-v3-turbo"].remaining, Some(57));
    }

    #[tokio::test]
    async fn both_models_exhausted_is_a_quota_error() {
        let (base, _) = mock(vec![(429, 0, "{}"), (429, 0, "{}")]).await;
        let e = transcribe(&Client::new(), &base, "k", &wav(), "vi", "", "whisper-large-v3").await.unwrap_err();
        assert_eq!(e.code, "QUOTA");
        assert_eq!(e.quota.len(), 2);
    }

    #[tokio::test]
    async fn bad_key_stops_without_trying_the_other_model() {
        let (base, seen) = mock(vec![(401, 100, r#"{"error":{"message":"Invalid API Key"}}"#)]).await;
        let e = transcribe(&Client::new(), &base, "k", &wav(), "vi", "", "whisper-large-v3").await.unwrap_err();
        assert_eq!(e.code, "NOKEY");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn empty_key_and_empty_audio_are_rejected_locally() {
        let c = Client::new();
        assert_eq!(transcribe(&c, "http://127.0.0.1:9", "", &wav(), "vi", "", "whisper-large-v3").await.unwrap_err().code, "NOKEY");
        assert_eq!(transcribe(&c, "http://127.0.0.1:9", "k", &[0u8; 10], "vi", "", "whisper-large-v3").await.unwrap_err().code, "BAD");
    }

    #[test]
    fn preferred_model_goes_first() {
        assert_eq!(model_order("whisper-large-v3-turbo"), vec!["whisper-large-v3-turbo", "whisper-large-v3"]);
        assert_eq!(model_order("bogus"), vec!["whisper-large-v3", "whisper-large-v3-turbo"]);
    }

    /// Real call against Groq. Run with: VOXA_GROQ_KEY_FILE=... VOXA_WAV=... cargo test -- --ignored live
    #[tokio::test]
    #[ignore]
    async fn live_groq_vietnamese() {
        let key = std::fs::read_to_string(std::env::var("VOXA_GROQ_KEY_FILE").unwrap()).unwrap();
        let wav = std::fs::read(std::env::var("VOXA_WAV").unwrap()).unwrap();
        let r = transcribe(&Client::new(), API, key.trim(), &wav, "vi", "", "whisper-large-v3").await.unwrap();
        println!("model={} text={:?} quota={:?}", r.model, r.text, r.quota);
        assert!(!r.text.is_empty());
    }
}
