//! GitHub Release UpdateChecker for Mirrly TG Proxy.

use serde::{Deserialize, Serialize};

const GITHUB_RELEASES_LATEST: &str =
    "https://api.github.com/repos/joycecurcirt539-dot/Mirrly-Proxy/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAssetInfo {
    pub name: String,
    pub download_url: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub tag_name: String,
    pub version_name: String,
    pub html_url: String,
    pub changelog_preview: String,
    pub release_notes: String,
    pub is_update_available: bool,
    pub expected_sha256: Option<String>,
    pub assets: Vec<ReleaseAssetInfo>,
}

pub async fn check_for_updates(current_version: &str) -> Result<UpdateCheckResult, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| e.to_string())?;

    let resp = client
        .get(GITHUB_RELEASES_LATEST)
        .header(
            "User-Agent",
            format!("Mirrly-Proxy-Desktop/{current_version}"),
        )
        .header("Accept", "application/vnd.github.v3+json")
        .send()
        .await
        .map_err(|e| format!("Update check request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("GitHub Releases returned HTTP {}", resp.status()));
    }

    let json: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let tag_name = json
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let version_name = tag_name.trim_start_matches('v').to_owned();
    let html_url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/joycecurcirt539-dot/Mirrly-Proxy/releases")
        .to_owned();
    let body = json
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let preview = body
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("---"))
        .unwrap_or("")
        .to_owned();

    let mut assets = Vec::new();
    if let Some(arr) = json.get("assets").and_then(|v| v.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_owned();
            let download_url = a
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_owned();
            let size_bytes = a.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            if !name.is_empty() && !download_url.is_empty() {
                assets.push(ReleaseAssetInfo {
                    name,
                    download_url,
                    size_bytes,
                });
            }
        }
    }

    let has_desktop_asset = has_windows_desktop_asset(&assets);
    let is_update_available = has_desktop_asset && compare_semver(&version_name, current_version).is_gt();
    let expected_sha256 = extract_installer_sha256(&body);
    Ok(UpdateCheckResult {
        current_version: current_version.to_owned(),
        tag_name,
        version_name,
        html_url,
        changelog_preview: preview,
        release_notes: body,
        is_update_available,
        expected_sha256,
        assets,
    })
}

fn extract_installer_sha256(body: &str) -> Option<String> {
    for line in body.lines() {
        let low = line.to_ascii_lowercase();
        if low.contains("mirrlyproxy-setup") || low.contains("sha-256") || low.contains("sha256") {
            for tok in line.split(|c: char| !c.is_ascii_hexdigit()) {
                if tok.len() == 64 {
                    return Some(tok.to_ascii_uppercase());
                }
            }
        }
    }
    None
}

fn has_windows_desktop_asset(assets: &[ReleaseAssetInfo]) -> bool {
    assets.iter().any(|a| {
        let low = a.name.trim().to_ascii_lowercase();
        low.ends_with(".exe") || low.ends_with(".msi") || low.ends_with(".zip")
    })
}

fn compare_semver(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        s.split(['.', '-', '+'])
            .filter_map(|p| p.parse::<u64>().ok())
            .collect()
    };
    let va = parse(a);
    let vb = parse(b);
    let len = va.len().max(vb.len());
    for i in 0..len {
        let x = va.get(i).copied().unwrap_or(0);
        let y = vb.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    std::cmp::Ordering::Equal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_ordering_matches_releases() {
        assert_eq!(compare_semver("2.1.4", "2.1.3"), std::cmp::Ordering::Greater);
        assert_eq!(compare_semver("2.1.3", "2.1.3"), std::cmp::Ordering::Equal);
        assert_eq!(compare_semver("2.0.9", "2.1.3"), std::cmp::Ordering::Less);
    }

    #[test]
    fn android_apk_only_release_does_not_trigger_windows_update() {
        let apk_only = vec![ReleaseAssetInfo {
            name: "MTGP-v2.9.0-universal.apk".to_owned(),
            download_url: "https://example.com/app.apk".to_owned(),
            size_bytes: 1024,
        }];
        assert!(!has_windows_desktop_asset(&apk_only));

        let with_exe = vec![ReleaseAssetInfo {
            name: "MirrlyProxy-Setup.exe".to_owned(),
            download_url: "https://example.com/setup.exe".to_owned(),
            size_bytes: 2048,
        }];
        assert!(has_windows_desktop_asset(&with_exe));
    }

    #[test]
    fn updater_targets_mirrly_proxy_repo_and_extracts_sha256() {
        assert!(GITHUB_RELEASES_LATEST.contains("joycecurcirt539-dot/Mirrly-Proxy/"));
        let notes = "* **MirrlyProxy-Setup.exe SHA-256**: `74c4ffd3906e8ef5f3ce4137ad21cf3c13b58d995ad7d3a265ae462b7785627e`";
        let sha = extract_installer_sha256(notes);
        assert_eq!(
            sha.as_deref(),
            Some("74C4FFD3906E8EF5F3CE4137AD21CF3C13B58D995AD7D3A265AE462B7785627E")
        );
    }
}
