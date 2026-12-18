//! Cloudflare OAuth2 PKCE (port 8976) & Workers API auto-deployment engine.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mirrly_masque::dpapi;
use reqwest::multipart::{Form, Part};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::Notify,
};

use crate::{logs, windows_os};

const WRANGLER_CLIENT_ID: &str = "54d11594-84e4-41aa-b438-e81b8fa78ee7";
const CALLBACK_PORT: u16 = 8976;
const REDIRECT_URI: &str = "http://localhost:8976/oauth/callback";
const AUTH_URL: &str = "https://dash.cloudflare.com/oauth2/auth";
const TOKEN_URL: &str = "https://dash.cloudflare.com/oauth2/token";
const BASE_API: &str = "https://api.cloudflare.com/client/v4";
const OAUTH_SCOPES: &str = "account:read user:read workers:write workers_kv:write workers_routes:write workers_scripts:write workers_tail:read ai:read ai:write offline_access";
const CF_AUTH_ENTROPY: &[u8] = b"MirrlyTgProxy.CloudflareAuth.v1";

pub const EMBEDDED_WORKER_JS: &str = include_str!("../../../assets/worker.js");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudflareTokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_unix_sec: u64,
    pub is_api_token: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudflareAccount {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudflareWorkerSummary {
    pub id: String,
    pub created_on: String,
    pub modified_on: String,
    pub full_domain: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudflareStatusDto {
    pub authorized: bool,
    pub is_api_token: bool,
    pub oauth_state: String, // "idle" | "waiting_callback" | "exchanging" | "success" | "error"
    pub oauth_error: Option<String>,
    pub selected_account_id: Option<String>,
    pub subdomain: Option<String>,
}

pub struct CloudflareManager {
    data_dir: PathBuf,
    tokens: Mutex<Option<CloudflareTokens>>,
    oauth_state: Mutex<String>,
    oauth_error: Mutex<Option<String>>,
    selected_account_id: Mutex<Option<String>>,
    subdomain_cache: Mutex<Option<String>>,
    cancel_oauth: Mutex<Option<Arc<Notify>>>,
}

impl CloudflareManager {
    pub fn new(data_dir: PathBuf) -> Self {
        let loaded = load_tokens(&data_dir);
        Self {
            data_dir,
            tokens: Mutex::new(loaded),
            oauth_state: Mutex::new("idle".to_owned()),
            oauth_error: Mutex::new(None),
            selected_account_id: Mutex::new(None),
            subdomain_cache: Mutex::new(None),
            cancel_oauth: Mutex::new(None),
        }
    }

    pub fn status(&self) -> CloudflareStatusDto {
        CloudflareStatusDto {
            authorized: self.tokens.lock().expect("tok").is_some(),
            is_api_token: self
                .tokens
                .lock()
                .expect("tok")
                .as_ref()
                .is_some_and(|t| t.is_api_token),
            oauth_state: self.oauth_state.lock().expect("st").clone(),
            oauth_error: self.oauth_error.lock().expect("err").clone(),
            selected_account_id: self.selected_account_id.lock().expect("acc").clone(),
            subdomain: self.subdomain_cache.lock().expect("sub").clone(),
        }
    }

    pub fn set_api_token(&self, token: &str) -> Result<(), String> {
        let trimmed = token.trim();
        if trimmed.len() < 20 {
            return Err("API token appears invalid or too short".to_owned());
        }
        let toks = CloudflareTokens {
            access_token: trimmed.to_owned(),
            refresh_token: None,
            expires_at_unix_sec: u64::MAX,
            is_api_token: true,
        };
        save_tokens(&self.data_dir, &toks)?;
        *self.tokens.lock().expect("tok") = Some(toks);
        *self.oauth_state.lock().expect("st") = "success".to_owned();
        *self.oauth_error.lock().expect("err") = None;
        Ok(())
    }

    pub fn logout(&self) {
        let p = auth_path(&self.data_dir);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
        *self.tokens.lock().expect("tok") = None;
        *self.selected_account_id.lock().expect("acc") = None;
        *self.subdomain_cache.lock().expect("sub") = None;
        *self.oauth_state.lock().expect("st") = "idle".to_owned();
        *self.oauth_error.lock().expect("err") = None;
    }

    pub async fn start_oauth_pkce(self: &Arc<Self>) -> Result<(), String> {
        if let Some(prev) = self.cancel_oauth.lock().expect("cancel").take() {
            prev.notify_waiters();
        }

        let mut verifier_bytes = [0_u8; 32];
        getrandom::getrandom(&mut verifier_bytes).map_err(|e| e.to_string())?;
        let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut state_bytes = [0_u8; 16];
        getrandom::getrandom(&mut state_bytes).map_err(|e| e.to_string())?;
        let state_token = URL_SAFE_NO_PAD.encode(state_bytes);

        let listener = TcpListener::bind(("127.0.0.1", CALLBACK_PORT))
            .await
            .map_err(|e| format!("Port {CALLBACK_PORT} is busy or unavailable: {e}"))?;

        let auth_url = format!(
            "{AUTH_URL}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
            pct_encode(WRANGLER_CLIENT_ID),
            pct_encode(REDIRECT_URI),
            pct_encode(OAUTH_SCOPES),
            pct_encode(&state_token),
            pct_encode(&challenge)
        );

        *self.oauth_state.lock().expect("st") = "waiting_callback".to_owned();
        *self.oauth_error.lock().expect("err") = None;

        let cancel = Arc::new(Notify::new());
        *self.cancel_oauth.lock().expect("cancel") = Some(Arc::clone(&cancel));

        windows_os::open_validated_uri(&auth_url)?;
        logs::log_info("CloudflareOAuth", "Opened Cloudflare PKCE browser flow");

        let this = Arc::clone(self);
        tokio::spawn(async move {
            let deadline = tokio::time::sleep(Duration::from_secs(240));
            tokio::pin!(deadline);

            loop {
                tokio::select! {
                    _ = cancel.notified() => break,
                    _ = &mut deadline => {
                        *this.oauth_state.lock().expect("st") = "error".to_owned();
                        *this.oauth_error.lock().expect("err") = Some("OAuth login timed out".to_owned());
                        break;
                    }
                    accept_res = listener.accept() => {
                        let Ok((mut stream, _)) = accept_res else { continue; };
                        let mut buf = vec![0_u8; 8192];
                        let n = match stream.read(&mut buf).await {
                            Ok(n) if n > 0 => n,
                            _ => continue,
                        };
                        let req_text = String::from_utf8_lossy(&buf[..n]);
                        let first_line = req_text.lines().next().unwrap_or("");
                        let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("/");

                        if !path_and_query.starts_with("/oauth/callback") {
                            let body = "OK";
                            let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                            let _ = stream.write_all(resp.as_bytes()).await;
                            continue;
                        }

                        let query_str = path_and_query.split_once('?').map(|x| x.1).unwrap_or("");
                        let params = parse_query(query_str);
                        if let Some(err_param) = params.get("error") {
                            let desc = params.get("error_description").cloned().unwrap_or_else(|| err_param.clone());
                            send_html_response(&mut stream, "Authorization Declined", &desc, false).await;
                            *this.oauth_state.lock().expect("st") = "error".to_owned();
                            *this.oauth_error.lock().expect("err") = Some(desc);
                            break;
                        }

                        let got_state = params.get("state").map(String::as_str).unwrap_or("");
                        let Some(code) = params.get("code") else {
                            send_html_response(&mut stream, "Missing Code", "OAuth code missing", false).await;
                            continue;
                        };
                        if got_state != state_token {
                            send_html_response(&mut stream, "State Mismatch", "PKCE state validation failed", false).await;
                            *this.oauth_state.lock().expect("st") = "error".to_owned();
                            *this.oauth_error.lock().expect("err") = Some("PKCE state mismatch".to_owned());
                            break;
                        }

                        *this.oauth_state.lock().expect("st") = "exchanging".to_owned();
                        match exchange_code_for_tokens(code, &verifier).await {
                            Ok(toks) => {
                                let _ = save_tokens(&this.data_dir, &toks);
                                *this.tokens.lock().expect("tok") = Some(toks);
                                *this.oauth_state.lock().expect("st") = "success".to_owned();
                                *this.oauth_error.lock().expect("err") = None;
                                send_html_response(
                                    &mut stream,
                                    "Cloudflare Connected",
                                    "Authorization complete. Return to Mirrly TG Proxy.",
                                    true,
                                ).await;
                            }
                            Err(err) => {
                                *this.oauth_state.lock().expect("st") = "error".to_owned();
                                *this.oauth_error.lock().expect("err") = Some(err.clone());
                                send_html_response(&mut stream, "Token Exchange Error", &err, false).await;
                            }
                        }
                        break;
                    }
                }
            }
        });

        Ok(())
    }

    async fn valid_access_token(&self) -> Result<String, String> {
        let current = self
            .tokens
            .lock()
            .expect("tok")
            .clone()
            .ok_or_else(|| "Cloudflare is not authorized".to_owned())?;
        if current.is_api_token {
            return Ok(current.access_token);
        }
        let now = now_unix_sec();
        if current.expires_at_unix_sec > now + 60 {
            return Ok(current.access_token);
        }
        let Some(refresh_tok) = current.refresh_token.clone() else {
            return Ok(current.access_token);
        };
        let fresh = refresh_oauth_tokens(&refresh_tok).await?;
        save_tokens(&self.data_dir, &fresh)?;
        *self.tokens.lock().expect("tok") = Some(fresh.clone());
        Ok(fresh.access_token)
    }

    pub async fn list_accounts(&self) -> Result<Vec<CloudflareAccount>, String> {
        let token = self.valid_access_token().await?;
        let client = api_client()?;
        let resp = client
            .get(format!("{BASE_API}/accounts"))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status();
        let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(extract_cf_error(&json, status.as_u16()));
        }
        let mut out = Vec::new();
        if let Some(arr) = json.get("result").and_then(|v| v.as_array()) {
            for obj in arr {
                if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
                    let name = obj
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Account")
                        .to_owned();
                    out.push(CloudflareAccount {
                        id: id.to_owned(),
                        name,
                    });
                }
            }
        }
        if let Some(first) = out.first() {
            *self.selected_account_id.lock().expect("acc") = Some(first.id.clone());
        }
        Ok(out)
    }

    pub async fn get_or_ensure_subdomain(
        &self,
        account_id: &str,
        desired_prefix: Option<&str>,
    ) -> Result<Option<String>, String> {
        let token = self.valid_access_token().await?;
        let client = api_client()?;
        let resp = client
            .get(format!("{BASE_API}/accounts/{account_id}/workers/subdomain"))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;

        if resp.status().as_u16() != 404 {
            let status = resp.status();
            let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
            if !status.is_success() {
                return Err(extract_cf_error(&json, status.as_u16()));
            }
            if let Some(sub) = json
                .get("result")
                .and_then(|r| r.get("subdomain"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            {
                *self.subdomain_cache.lock().expect("sub") = Some(sub.to_owned());
                return Ok(Some(sub.to_owned()));
            }
        }

        let Some(sub_to_create) = desired_prefix.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(None);
        };
        let put_resp = client
            .put(format!("{BASE_API}/accounts/{account_id}/workers/subdomain"))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "subdomain": sub_to_create }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let put_status = put_resp.status();
        let json: serde_json::Value = put_resp.json().await.map_err(|e| e.to_string())?;
        if !put_status.is_success() {
            return Err(extract_cf_error(&json, put_status.as_u16()));
        }
        let created = json
            .get("result")
            .and_then(|r| r.get("subdomain"))
            .and_then(|v| v.as_str())
            .unwrap_or(sub_to_create)
            .to_owned();
        *self.subdomain_cache.lock().expect("sub") = Some(created.clone());
        Ok(Some(created))
    }

    pub async fn list_workers(
        &self,
        account_id: &str,
        subdomain: Option<&str>,
    ) -> Result<Vec<CloudflareWorkerSummary>, String> {
        let token = self.valid_access_token().await?;
        let client = api_client()?;
        let resp = client
            .get(format!("{BASE_API}/accounts/{account_id}/workers/scripts"))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = resp.status();
        let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        if !status.is_success() {
            return Err(extract_cf_error(&json, status.as_u16()));
        }
        let mut out = Vec::new();
        if let Some(arr) = json.get("result").and_then(|v| v.as_array()) {
            for obj in arr {
                if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
                    let full_domain = subdomain.filter(|s| !s.is_empty()).map(|s| format!("{id}.{s}.workers.dev"));
                    out.push(CloudflareWorkerSummary {
                        id: id.to_owned(),
                        created_on: obj.get("created_on").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
                        modified_on: obj.get("modified_on").and_then(|v| v.as_str()).unwrap_or("").to_owned(),
                        full_domain,
                    });
                }
            }
        }
        Ok(out)
    }

    pub async fn deploy_mirrly_worker(
        &self,
        account_id: &str,
        script_name: &str,
    ) -> Result<String, String> {
        let clean_name: String = script_name
            .trim()
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        if clean_name.is_empty() {
            return Err("Worker script name is empty or invalid".to_owned());
        }

        let random_sub = format!(
            "mirrly-{}",
            &uuid::Uuid::new_v4().simple().to_string()[..8]
        );
        let subdomain = self
            .get_or_ensure_subdomain(account_id, Some(&random_sub))
            .await?
            .ok_or_else(|| "Cloudflare workers.dev subdomain unavailable".to_owned())?;

        let token = self.valid_access_token().await?;
        let client = api_client()?;

        let metadata = serde_json::json!({
            "main_module": "worker.js",
            "compatibility_date": "2026-09-29"
        })
        .to_string();

        let form = Form::new()
            .part(
                "metadata",
                Part::text(metadata)
                    .mime_str("application/json")
                    .map_err(|e| e.to_string())?,
            )
            .part(
                "worker.js",
                Part::text(EMBEDDED_WORKER_JS)
                    .file_name("worker.js")
                    .mime_str("application/javascript+module")
                    .map_err(|e| e.to_string())?,
            );

        let put_resp = client
            .put(format!(
                "{BASE_API}/accounts/{account_id}/workers/scripts/{clean_name}"
            ))
            .bearer_auth(&token)
            .multipart(form)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let put_status = put_resp.status();
        let put_json: serde_json::Value = put_resp.json().await.map_err(|e| e.to_string())?;
        if !put_status.is_success() {
            return Err(extract_cf_error(&put_json, put_status.as_u16()));
        }

        // Enable workers.dev route
        let sub_resp = client
            .post(format!(
                "{BASE_API}/accounts/{account_id}/workers/scripts/{clean_name}/subdomain"
            ))
            .bearer_auth(&token)
            .json(&serde_json::json!({ "enabled": true }))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let sub_status = sub_resp.status();
        let sub_json: serde_json::Value = sub_resp.json().await.map_err(|e| e.to_string())?;
        if !sub_status.is_success() {
            return Err(extract_cf_error(&sub_json, sub_status.as_u16()));
        }

        let domain = format!("{clean_name}.{subdomain}.workers.dev");
        logs::log_info("CloudflareDeploy", &format!("Deployed Mirrly worker: {domain}"));
        Ok(domain)
    }

    pub async fn delete_worker(&self, account_id: &str, script_name: &str) -> Result<(), String> {
        let token = self.valid_access_token().await?;
        let client = api_client()?;
        let resp = client
            .delete(format!(
                "{BASE_API}/accounts/{account_id}/workers/scripts/{script_name}"
            ))
            .bearer_auth(&token)
            .send()
            .await
            .map_err(|e| e.to_string())?;
        if !resp.status().is_success() {
            let status = resp.status().as_u16();
            let json: serde_json::Value = resp.json().await.unwrap_or_default();
            return Err(extract_cf_error(&json, status));
        }
        Ok(())
    }
}

async fn exchange_code_for_tokens(code: &str, verifier: &str) -> Result<CloudflareTokens, String> {
    let client = api_client()?;
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", WRANGLER_CLIENT_ID),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(extract_cf_error(&json, status.as_u16()));
    }
    let access_token = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing access_token in OAuth response".to_owned())?
        .to_owned();
    let refresh_token = json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned);
    let expires_in = json.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
    Ok(CloudflareTokens {
        access_token,
        refresh_token,
        expires_at_unix_sec: now_unix_sec().saturating_add(expires_in),
        is_api_token: false,
    })
}

async fn refresh_oauth_tokens(refresh_token: &str) -> Result<CloudflareTokens, String> {
    let client = api_client()?;
    let resp = client
        .post(TOKEN_URL)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", WRANGLER_CLIENT_ID),
            ("refresh_token", refresh_token),
        ])
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = resp.status();
    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        return Err(extract_cf_error(&json, status.as_u16()));
    }
    let access_token = json
        .get("access_token")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing refreshed access_token".to_owned())?
        .to_owned();
    let refresh_token = json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .map(ToOwned::to_owned)
        .or_else(|| Some(refresh_token.to_owned()));
    let expires_in = json.get("expires_in").and_then(|v| v.as_u64()).unwrap_or(3600);
    Ok(CloudflareTokens {
        access_token,
        refresh_token,
        expires_at_unix_sec: now_unix_sec().saturating_add(expires_in),
        is_api_token: false,
    })
}

fn api_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())
}

fn auth_path(dir: &Path) -> PathBuf {
    dir.join("cloudflare_auth.dpapi")
}

fn load_tokens(dir: &Path) -> Option<CloudflareTokens> {
    let bytes = dpapi::read_protected_file(&auth_path(dir), CF_AUTH_ENTROPY).ok()??;
    serde_json::from_slice(&bytes).ok()
}

fn save_tokens(dir: &Path, tokens: &CloudflareTokens) -> Result<(), String> {
    let bytes = serde_json::to_vec(tokens).map_err(|e| e.to_string())?;
    dpapi::write_protected_file(&auth_path(dir), &bytes, CF_AUTH_ENTROPY)
        .map_err(|e| e.to_string())
}

fn now_unix_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn extract_cf_error(json: &serde_json::Value, code: u16) -> String {
    if let Some(msg) = json
        .get("errors")
        .and_then(|e| e.as_array())
        .and_then(|a| a.first())
        .and_then(|o| o.get("message"))
        .and_then(|m| m.as_str())
    {
        return format!("Cloudflare HTTP {code}: {msg}");
    }
    if let Some(msg) = json.get("error_description").and_then(|v| v.as_str()) {
        return format!("Cloudflare HTTP {code}: {msg}");
    }
    format!("Cloudflare API failed (HTTP {code})")
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn build_oauth_html_response(title: &str, detail: &str, ok: bool) -> String {
    let accent = if ok { "#00F5D4" } else { "#FF4757" };
    let safe_title = html_escape(title);
    let safe_detail = html_escape(detail);
    let html = format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>{safe_title}</title></head><body style='margin:0;background:#000;color:#fff;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh'><div style='border:1px solid {accent};border-radius:16px;padding:28px 32px;max-width:420px;text-align:center'><h2 style='margin:0 0 10px;color:{accent}'>{safe_title}</h2><p style='margin:0;color:#b0b8c4'>{safe_detail}</p></div></body></html>"
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    )
}

async fn send_html_response(
    stream: &mut tokio::net::TcpStream,
    title: &str,
    detail: &str,
    ok: bool,
) {
    let resp = build_oauth_html_response(title, detail, ok);
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.flush().await;
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(pct_decode(k), pct_decode(v));
        }
    }
    map
}

fn pct_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn pct_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_html_response_escapes_xss_payloads_and_sets_csp() {
        let resp = build_oauth_html_response(
            "Error <img src=x onerror=alert(1)>",
            "<script>alert('xss')</script>",
            false,
        );
        assert!(resp.contains("Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'"));
        assert!(!resp.contains("<script>"));
        assert!(!resp.contains("<img"));
        assert!(resp.contains("&lt;script&gt;alert(&#39;xss&#39;)&lt;/script&gt;"));
    }
}
