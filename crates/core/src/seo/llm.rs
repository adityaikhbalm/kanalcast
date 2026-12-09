use crate::config::{AppConfig, SecretStore};
use crate::error::{KanalCastError, Result};
use crate::http::{api_client, error_snippet, validate_outbound_api_base_url};
use std::path::Path;

pub fn is_localhost_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return false;
    }
    crate::http::is_localhost_url(raw)
}

fn sanitized_endpoint_label(endpoint: &str) -> String {
    url::Url::parse(endpoint)
        .ok()
        .map(|u| format!("{}{}", u.host_str().unwrap_or("unknown"), u.path()))
        .unwrap_or_else(|| "endpoint".to_string())
}

fn validate_safe_gemini_model_id(model: &str) -> Result<&str> {
    let clean = model.trim();
    if clean.is_empty()
        || clean.len() > 128
        || clean.contains("..")
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(KanalCastError::Config(
            "Invalid Gemini model ID. Use only alphanumeric characters and - _ . (no path traversal).".into(),
        ));
    }
    Ok(clean)
}

/// Resolves an OpenAI or OpenAI-compatible chat completions endpoint from a base URL.
pub fn resolve_openai_chat_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/chat/completions".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "LLM Base URL")?;
    if trimmed.ends_with("/chat/completions") {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}/chat/completions"))
    }
}

/// Resolves an OpenAI or OpenAI-compatible `/models` endpoint from a base URL.
pub fn resolve_openai_models_url(base_url: &str) -> Result<String> {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Ok("https://api.openai.com/v1/models".to_string());
    }
    let _validated = validate_outbound_api_base_url(trimmed, "Base URL")?;
    if trimmed.ends_with("/models") {
        Ok(trimmed.to_string())
    } else {
        let root = trimmed
            .strip_suffix("/chat/completions")
            .or_else(|| trimmed.strip_suffix("/audio/transcriptions"))
            .unwrap_or(trimmed)
            .trim_end_matches('/');
        Ok(format!("{root}/models"))
    }
}

/// Fetches available model IDs directly from Gemini, Anthropic, OpenAI, or any OpenAI-compatible `/models` API.
pub async fn fetch_available_models(
    provider: &str,
    base_url: Option<&str>,
    api_key: Option<&str>,
) -> Result<Vec<String>> {
    let prov = provider.trim().to_ascii_lowercase();
    let client = api_client();
    let key = api_key
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref k) = key {
        let lower = k.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err(KanalCastError::Config(
                "Stored API key looks like a URL (http:// or https://) instead of an API key. Paste your real API key in Settings -> AI & Whisper and click Save Configuration."
                    .into(),
            ));
        }
    }

    let mut models: Vec<String> = match prov.as_str() {
        "gemini" => {
            let k = key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is required to list Google Gemini models.".into(),
                )
            })?;
            let resp = client
                .get("https://generativelanguage.googleapis.com/v1beta/models")
                .header("x-goog-api-key", &k)
                .send()
                .await?;
            let status = resp.status();
            let text =
                crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "gemini").await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "gemini".into(),
                    message: format!("Gemini models returned {status}: {}", error_snippet(&text, 300)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            val["models"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter(|m| {
                            m["supportedGenerationMethods"]
                                .as_array()
                                .map(|methods| {
                                    methods
                                        .iter()
                                        .any(|x| x.as_str() == Some("generateContent"))
                                })
                                .unwrap_or(true)
                        })
                        .filter_map(|m| m["name"].as_str())
                        .map(|n| n.strip_prefix("models/").unwrap_or(n).to_string())
                        .collect()
                })
                .unwrap_or_default()
        }
        "anthropic" => {
            let k = key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is required to list Anthropic models.".into(),
                )
            })?;
            let resp = client
                .get("https://api.anthropic.com/v1/models")
                .header("x-api-key", &k)
                .header("anthropic-version", "2023-06-01")
                .send()
                .await?;
            let status = resp.status();
            let text =
                crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "anthropic").await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "anthropic".into(),
                    message: format!("Anthropic models returned {status}: {}", error_snippet(&text, 300)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            val["data"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m["id"].as_str().map(String::from))
                        .collect()
                })
                .unwrap_or_default()
        }
        "openai" | "openai_compatible" => {
            let base = if prov == "openai" {
                ""
            } else {
                base_url.unwrap_or("")
            };
            if prov == "openai_compatible" && base.trim().is_empty() {
                return Err(KanalCastError::Config(
                    "Enter an AI Base URL first (e.g., https://openrouter.ai/api/v1 or http://127.0.0.1:11434/v1).".into(),
                ));
            }
            let endpoint = resolve_openai_models_url(base)?;
            if key.is_none() && !is_localhost_url(&endpoint) {
                return Err(KanalCastError::Config(
                    "API key is required to list models for non-local endpoints.".into(),
                ));
            }
            let mut req = client.get(&endpoint);
            // Never transmit cloud API keys over plaintext localhost HTTP endpoints.
            if !is_localhost_url(&endpoint) {
                if let Some(k) = key.as_deref() {
                    req = req.bearer_auth(k);
                }
            }
            let resp = req.send().await?;
            let status = resp.status();
            let text = crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "llm").await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "llm".into(),
                    message: format!(
                        "Models endpoint ({}) returned {status}: {}",
                        sanitized_endpoint_label(&endpoint),
                        error_snippet(&text, 300)
                    ),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            if let Some(arr) = val["data"].as_array() {
                arr.iter()
                    .filter_map(|m| m["id"].as_str().map(String::from))
                    .collect()
            } else if let Some(arr) = val["models"].as_array() {
                arr.iter()
                    .filter_map(|m| m["name"].as_str().or_else(|| m["id"].as_str()).map(String::from))
                    .collect()
            } else {
                Vec::new()
            }
        }
        other => {
            return Err(KanalCastError::Config(format!(
                "Unsupported AI provider '{other}'. Expected gemini, openai, openai_compatible, or anthropic."
            )));
        }
    };

    models.sort();
    models.dedup();
    Ok(models)
}

/// Extracts the first balanced JSON object from LLM text that may include markdown fences
/// or trailing explanation containing stray braces.
pub fn extract_json_object(raw: &str) -> &str {
    let cleaned = raw
        .trim()
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();
    let Some(start) = cleaned.find('{') else {
        return cleaned;
    };
    let mut depth = 0usize;
    let mut in_str = false;
    let mut escaped = false;
    for (rel_idx, ch) in cleaned[start..].char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &cleaned[start..=start + rel_idx];
                }
            }
            _ => {}
        }
    }
    if let Some(end) = cleaned.rfind('}') {
        if start < end {
            return &cleaned[start..=end];
        }
    }
    cleaned
}

async fn call_openai_compatible(
    client: &reqwest::Client,
    endpoint: &str,
    api_key: Option<&str>,
    model: &str,
    system: Option<&str>,
    prompt: &str,
    expect_json: bool,
) -> Result<String> {
    let build_req = |with_json_fmt: bool| {
        let mut messages = Vec::new();
        if let Some(sys) = system.map(str::trim).filter(|s| !s.is_empty()) {
            messages.push(serde_json::json!({ "role": "system", "content": sys }));
        }
        messages.push(serde_json::json!({ "role": "user", "content": prompt }));
        let mut body = serde_json::json!({
            "model": model,
            "messages": messages
        });
        if with_json_fmt {
            body["response_format"] = serde_json::json!({ "type": "json_object" });
        }
        let mut req = client.post(endpoint).json(&body);
        if !is_localhost_url(endpoint) {
            if let Some(key) = api_key.filter(|k| !k.is_empty()) {
                req = req.bearer_auth(key);
            }
        }
        req
    };

    let resp = build_req(expect_json).send().await?;
    let resp = if expect_json && (resp.status().as_u16() == 400 || resp.status().as_u16() == 422) {
        // Some OpenAI-compatible proxies and local models reject `response_format: json_object`.
        build_req(false).send().await?
    } else {
        resp
    };

    let status = resp.status();
    let body_text = crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "llm").await?;
    if !status.is_success() {
        let hint = if status.as_u16() == 404 {
            format!(
                " (Model '{model}' may not exist on this endpoint; click 'Load Models' in Settings -> AI & Whisper to pick an available model ID.)"
            )
        } else {
            String::new()
        };
        return Err(KanalCastError::PlatformApi {
            platform: "llm".into(),
            message: format!(
                "AI endpoint ({}) returned {status}: {}{hint}",
                sanitized_endpoint_label(endpoint),
                error_snippet(&body_text, 400)
            ),
        });
    }
    let val: serde_json::Value = serde_json::from_str(&body_text)?;
    let text = val["choices"][0]["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| KanalCastError::PlatformApi {
            platform: "llm".into(),
            message: "AI provider returned an empty or filtered response.".into(),
        })?;
    Ok(text.to_string())
}

pub(super) async fn call_configured_llm(cfg: &AppConfig, prompt: &str, expect_json: bool) -> Result<String> {
    call_configured_llm_with_system(cfg, None, prompt, expect_json).await
}

async fn call_configured_llm_with_system(
    cfg: &AppConfig,
    system: Option<&str>,
    prompt: &str,
    expect_json: bool,
) -> Result<String> {
    let provider = cfg.llm_provider.trim().to_ascii_lowercase();
    let api_key = SecretStore::llm_api_key_for_provider_async(cfg.clone(), provider.clone()).await;
    if let Some(ref k) = api_key {
        let lower = k.trim().to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            return Err(KanalCastError::Config(
                "Stored API key looks like a URL (http:// or https://) instead of an API key. Paste your real API key in Settings -> AI & Whisper and click Save Configuration."
                    .into(),
            ));
        }
    }
    let client = api_client();

    match provider.as_str() {
        "openai" | "openai_compatible" => {
            let endpoint = if provider == "openai_compatible" {
                if cfg.llm_base_url.trim().is_empty() {
                    return Err(KanalCastError::Config(
                        "LLM_BASE_URL is required when Provider AI is set to OpenAI-Compatible.".into(),
                    ));
                }
                resolve_openai_chat_url(&cfg.llm_base_url)?
            } else {
                resolve_openai_chat_url("")?
            };
            if api_key.is_none() && !is_localhost_url(&endpoint) {
                return Err(KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your API key in Settings first.".into(),
                ));
            }
            call_openai_compatible(
                &client,
                &endpoint,
                api_key.as_deref(),
                &cfg.llm_model,
                system,
                prompt,
                expect_json,
            )
            .await
        }
        "anthropic" => {
            let key = api_key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your Anthropic API key in Settings first.".into(),
                )
            })?;
            let mut body = serde_json::json!({
                "model": cfg.llm_model,
                "max_tokens": if expect_json { 3000 } else { 1024 },
                "messages": [{ "role": "user", "content": prompt }]
            });
            if let Some(sys) = system.map(str::trim).filter(|s| !s.is_empty()) {
                body["system"] = serde_json::json!(sys);
            }
            let resp = client
                .post("https://api.anthropic.com/v1/messages")
                .header("x-api-key", &key)
                .header("anthropic-version", "2023-06-01")
                .json(&body)
                .send()
                .await?;
            let status = resp.status();
            let text =
                crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "anthropic").await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "anthropic".into(),
                    message: format!("Anthropic returned {status}: {}", error_snippet(&text, 400)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            let reply = val["content"][0]["text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| KanalCastError::PlatformApi {
                    platform: "anthropic".into(),
                    message: "Anthropic returned an empty or filtered response.".into(),
                })?;
            Ok(reply.to_string())
        }
        "gemini" => {
            let key = api_key.ok_or_else(|| {
                KanalCastError::Config(
                    "LLM_API_KEY is not configured. Save your Gemini API key in Settings first.".into(),
                )
            })?;
            let model = validate_safe_gemini_model_id(&cfg.llm_model)?;
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
            );
            let mut body = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }]
            });
            if let Some(sys) = system.map(str::trim).filter(|s| !s.is_empty()) {
                body["systemInstruction"] = serde_json::json!({ "parts": [{ "text": sys }] });
            }
            if expect_json {
                body["generationConfig"] = serde_json::json!({ "responseMimeType": "application/json" });
            }
            let resp = client
                .post(&url)
                .header("x-goog-api-key", &key)
                .json(&body)
                .send()
                .await?;
            let status = resp.status();
            let text =
                crate::http::read_response_text_capped(resp, 8 * 1024 * 1024, "gemini").await?;
            if !status.is_success() {
                return Err(KanalCastError::PlatformApi {
                    platform: "gemini".into(),
                    message: format!("Gemini returned {status}: {}", error_snippet(&text, 400)),
                });
            }
            let val: serde_json::Value = serde_json::from_str(&text)?;
            let reply = val["candidates"][0]["content"]["parts"][0]["text"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    let finish = val["candidates"][0]["finishReason"]
                        .as_str()
                        .unwrap_or("EMPTY");
                    KanalCastError::PlatformApi {
                        platform: "gemini".into(),
                        message: format!(
                            "Gemini returned an empty or safety-filtered response (finishReason={finish})."
                        ),
                    }
                })?;
            Ok(reply.to_string())
        }
        other => Err(KanalCastError::Config(format!(
            "Unsupported AI provider '{other}'. Expected gemini, openai, openai_compatible, or anthropic."
        ))),
    }
}

/// Sends a general-purpose text prompt to the user's configured LLM provider using native system roles.
pub async fn call_llm_text(cfg: &AppConfig, system: &str, prompt: &str) -> Result<String> {
    let reply = call_configured_llm_with_system(cfg, Some(system), prompt, false).await?;
    Ok(reply.trim().to_string())
}


/// Sends a lightweight probe request to verify the configured AI provider, model, base URL, and key.
pub async fn test_llm_connection(cfg: &AppConfig) -> Result<String> {
    let started = std::time::Instant::now();
    let reply = call_configured_llm(cfg, "Reply with the single word OK.", false).await?;
    let ms = started.elapsed().as_millis();
    let snippet: String = reply.trim().chars().take(40).collect();
    Ok(format!(
        "Connected to {} ({}) in {ms} ms. Reply: {}",
        cfg.llm_provider, cfg.llm_model, snippet
    ))
}

/// Extracts audio with FFmpeg and transcribes it to timed `.srt` via offline `whisper.cpp`
/// or an online OpenAI-compatible Whisper endpoint.
pub async fn transcribe_video_to_srt(video_path: &Path, cfg: &AppConfig) -> Result<String> {
    crate::whisper::transcribe_video_to_srt(video_path, cfg).await
}
