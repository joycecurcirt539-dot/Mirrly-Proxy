//! WARP registration, WARP+ license binding, account refresh, and DPAPI secret persistence.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use usque_core::{
    ConsumerEntitlement, ConsumerRegistrationClient, RegistrationOptions, WarpIdentity,
    parse_manual_warp_secret,
};
use zeroize::Zeroizing;

use crate::dpapi;

const IDENTITY_ENTROPY: &[u8] = b"MirrlyTgProxy.MasqueIdentity.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasqueAccountSummary {
    pub registered: bool,
    pub device_id: Option<String>,
    pub assigned_ipv4: Option<String>,
    pub assigned_ipv6: Option<String>,
    pub entitlement: String,
    pub account_type: String,
    pub has_license: bool,
    pub license_key: Option<String>,
    pub data_remaining_bytes: Option<i64>,
}

impl MasqueAccountSummary {
    pub fn empty() -> Self {
        Self {
            registered: false,
            device_id: None,
            assigned_ipv4: None,
            assigned_ipv6: None,
            entitlement: "none".to_owned(),
            account_type: "none".to_owned(),
            has_license: false,
            license_key: None,
            data_remaining_bytes: None,
        }
    }

    pub fn from_identity(id: &WarpIdentity, account_type: Option<&str>) -> Self {
        let ent = match id.entitlement() {
            Some(ConsumerEntitlement::WarpPlus) => "warp_plus",
            _ => "free",
        };
        let lic = id.license().map(str::trim).filter(|s| !s.is_empty());
        Self {
            registered: true,
            device_id: Some(id.device_id().to_owned()),
            assigned_ipv4: Some(id.assigned_ipv4.to_string()),
            assigned_ipv6: Some(id.assigned_ipv6.to_string()),
            entitlement: ent.to_owned(),
            account_type: account_type.unwrap_or(ent).to_owned(),
            has_license: lic.is_some(),
            license_key: lic.map(ToOwned::to_owned),
            data_remaining_bytes: None,
        }
    }
}

pub fn default_identity_path(data_dir: &Path) -> PathBuf {
    data_dir.join("masque_identity.dpapi")
}

pub fn load_identity(data_dir: &Path) -> Result<Option<WarpIdentity>, String> {
    let path = default_identity_path(data_dir);
    let Some(bytes) = dpapi::read_protected_file(&path, IDENTITY_ENTROPY).map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let text = Zeroizing::new(String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())?);
    let parsed = parse_manual_warp_secret(&text).map_err(|e| e.to_string())?;
    Ok(Some(parsed))
}

pub fn save_identity(data_dir: &Path, identity: &WarpIdentity) -> Result<(), String> {
    let portable = identity
        .to_portable_secret_json()
        .map_err(|e| e.to_string())?;
    let path = default_identity_path(data_dir);
    dpapi::write_protected_file(&path, portable.as_bytes(), IDENTITY_ENTROPY)
        .map_err(|e| e.to_string())
}

pub fn delete_identity(data_dir: &Path) -> Result<(), String> {
    let path = default_identity_path(data_dir);
    if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub async fn ensure_registered_identity(data_dir: &Path) -> Result<WarpIdentity, String> {
    if let Some(id) = load_identity(data_dir)? {
        return Ok(id);
    }
    register_free(data_dir, &default_device_name()).await
}

pub async fn register_free(data_dir: &Path, device_name: &str) -> Result<WarpIdentity, String> {
    let client = ConsumerRegistrationClient::new().map_err(|e| e.to_string())?;
    let opts = RegistrationOptions {
        terms_accepted: true,
        model: "Windows".to_owned(),
        device_name: Some(device_name.to_owned()),
        locale: "en_US".to_owned(),
    };
    let identity = client.register(&opts).await.map_err(|e| e.to_string())?;
    save_identity(data_dir, &identity)?;
    Ok(identity)
}

pub async fn bind_license(
    data_dir: &Path,
    license_key: &str,
    device_name: &str,
) -> Result<(WarpIdentity, MasqueAccountSummary), String> {
    let trimmed = license_key.trim();
    if trimmed.is_empty() {
        return Err("License key is empty".to_owned());
    }
    let mut identity = ensure_registered_identity(data_dir).await?;
    let client = ConsumerRegistrationClient::new().map_err(|e| e.to_string())?;
    client
        .bind_license(&identity, trimmed)
        .await
        .map_err(|e| e.to_string())?;
    let status = client
        .account_status(&identity)
        .await
        .map_err(|e| e.to_string())?;
    let refresh = client
        .refresh_endpoint_pin(&identity, Some(device_name))
        .await
        .map_err(|e| e.to_string())?;
    identity.endpoint_pin = refresh.endpoint_pin;
    identity.assigned_ipv4 = refresh.assigned_ipv4;
    identity.assigned_ipv6 = refresh.assigned_ipv6;
    identity.set_license(Some(trimmed.to_owned()));
    identity.set_entitlement(Some(status.entitlement));
    save_identity(data_dir, &identity)?;
    let summary = MasqueAccountSummary::from_identity(&identity, Some(&status.account_type));
    Ok((identity, summary))
}

pub async fn unbind_license(
    data_dir: &Path,
    device_name: &str,
) -> Result<(WarpIdentity, MasqueAccountSummary), String> {
    let mut identity = load_identity(data_dir)?
        .ok_or_else(|| "No MASQUE identity registered yet".to_owned())?;
    let client = ConsumerRegistrationClient::new().map_err(|e| e.to_string())?;
    client
        .unbind_license(&identity)
        .await
        .map_err(|e| e.to_string())?;
    let status = client
        .account_status(&identity)
        .await
        .map_err(|e| e.to_string())?;
    let refresh = client
        .refresh_endpoint_pin(&identity, Some(device_name))
        .await
        .map_err(|e| e.to_string())?;
    identity.endpoint_pin = refresh.endpoint_pin;
    identity.assigned_ipv4 = refresh.assigned_ipv4;
    identity.assigned_ipv6 = refresh.assigned_ipv6;
    identity.set_license(None);
    identity.set_entitlement(Some(status.entitlement));
    save_identity(data_dir, &identity)?;
    let summary = MasqueAccountSummary::from_identity(&identity, Some(&status.account_type));
    Ok((identity, summary))
}

pub async fn refresh_account_status(
    data_dir: &Path,
    device_name: &str,
) -> Result<MasqueAccountSummary, String> {
    let mut identity = load_identity(data_dir)?
        .ok_or_else(|| "No MASQUE identity registered yet".to_owned())?;
    let client = ConsumerRegistrationClient::new().map_err(|e| e.to_string())?;
    let status = client
        .account_status(&identity)
        .await
        .map_err(|e| e.to_string())?;
    let refresh = client
        .refresh_endpoint_pin(&identity, Some(device_name))
        .await
        .map_err(|e| e.to_string())?;
    identity.endpoint_pin = refresh.endpoint_pin;
    identity.assigned_ipv4 = refresh.assigned_ipv4;
    identity.assigned_ipv6 = refresh.assigned_ipv6;
    identity.set_entitlement(Some(status.entitlement));
    save_identity(data_dir, &identity)?;
    Ok(MasqueAccountSummary::from_identity(
        &identity,
        Some(&status.account_type),
    ))
}

pub fn import_secret(data_dir: &Path, secret: &str) -> Result<MasqueAccountSummary, String> {
    let identity = parse_manual_warp_secret(secret).map_err(|e| e.to_string())?;
    save_identity(data_dir, &identity)?;
    Ok(MasqueAccountSummary::from_identity(&identity, None))
}

pub fn export_secret(data_dir: &Path) -> Result<Zeroizing<String>, String> {
    let identity = load_identity(data_dir)?
        .ok_or_else(|| "No MASQUE identity stored".to_owned())?;
    identity
        .to_portable_secret_json()
        .map_err(|e| e.to_string())
}

pub fn default_device_name() -> String {
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "PC".to_owned());
    let clean: String = host
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    format!("Mirrly-{}", if clean.is_empty() { "WinPC" } else { &clean })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires live internet / api.cloudflareclient.com"]
    fn live_cloudflare_warp_register_and_dpapi_roundtrip() {
        let dir = std::env::temp_dir().join(format!("mirrly-warp-live-{}", uuid::Uuid::new_v4()));
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let id = register_free(&dir, "Mirrly-TestPC")
                .await
                .expect("WARP /reg registration failed");
            assert!(!id.device_id().is_empty());
            assert_eq!(id.assigned_ipv4.octets()[0], 172);

            let refreshed = refresh_account_status(&dir, "Mirrly-TestPC")
                .await
                .expect("WARP account refresh failed");
            assert!(refreshed.registered);
            assert!(refreshed.assigned_ipv4.is_some());
            println!(
                "Live WARP MASQUE registration OK: device_id={}, ipv4={:?}, ipv6={:?}",
                refreshed.device_id.as_deref().unwrap_or(""),
                refreshed.assigned_ipv4,
                refreshed.assigned_ipv6
            );

            let reloaded = load_identity(&dir).expect("DPAPI load").expect("some");
            assert_eq!(reloaded.device_id(), id.device_id());
        });
        let _ = std::fs::remove_dir_all(dir);
    }
}
