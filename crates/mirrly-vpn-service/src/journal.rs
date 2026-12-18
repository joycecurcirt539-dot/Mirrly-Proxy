//! Durable recovery journal for Windows VPN adapter, route, DNS, and WFP state.

use std::{
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    net::IpAddr,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use thiserror::Error;
use uuid::Uuid;

use crate::plan::ValidatedTunnelPlan;

pub const JOURNAL_SCHEMA_VERSION: u32 = 1;
pub const MAX_JOURNAL_BYTES: u64 = 1024 * 1024;

// Dedicated Mirrly Proxy WFP GUIDs (isolated from upstream Usque).
pub(crate) const WFP_PROVIDER_KEY: Uuid = Uuid::from_u128(0x9a4c210e_58b3_4d7a_a2d1_4418005e1a01);
pub(crate) const WFP_SUBLAYER_KEY: Uuid = Uuid::from_u128(0x9a4c210e_58b3_4d7a_a2d1_4418005e1a02);

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryPhase {
    Clean,
    Preparing,
    Prepared,
    Active,
    Recovering,
    RecoveryRequired,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OperationKind {
    Tunnel,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum MutationKind {
    WintunAdapter,
    EndpointBypass,
    KillSwitch,
    InterfaceConfiguration,
    Dns,
    PacketSession,
    DefaultRoutes,
    WfpMetadata,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MutationState {
    Intended,
    Applied,
    Restored,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RouteReceipt {
    pub destination: String,
    pub next_hop: Option<IpAddr>,
    pub next_hop_scope_id: u32,
    pub interface_luid: u64,
    pub metric: u32,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AddressReceipt {
    pub address: String,
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MutationReceipt {
    WintunAdapter {
        adapter_name: String,
        adapter_guid: Uuid,
        interface_luid: u64,
    },
    EndpointBypass {
        created: Vec<RouteReceipt>,
    },
    KillSwitch {
        provider_key: Uuid,
        sublayer_key: Uuid,
        filter_keys: Vec<Uuid>,
        filter_ids: Vec<u64>,
    },
    InterfaceConfiguration {
        interface_luid: u64,
        previous_ipv4_mtu: Option<u32>,
        previous_ipv6_mtu: Option<u32>,
        created_addresses: Vec<AddressReceipt>,
    },
    Dns {
        interface_guid: Uuid,
        previous_automatic: bool,
        previous_servers: Vec<IpAddr>,
    },
    PacketSession {
        session_id: Uuid,
        ring_capacity: u32,
    },
    DefaultRoutes {
        created: Vec<RouteReceipt>,
        replaced: Vec<RouteReceipt>,
    },
    WfpMetadata {
        provider_key: Uuid,
        sublayer_key: Uuid,
    },
}

impl MutationReceipt {
    pub const fn kind(&self) -> MutationKind {
        match self {
            Self::WintunAdapter { .. } => MutationKind::WintunAdapter,
            Self::EndpointBypass { .. } => MutationKind::EndpointBypass,
            Self::KillSwitch { .. } => MutationKind::KillSwitch,
            Self::InterfaceConfiguration { .. } => MutationKind::InterfaceConfiguration,
            Self::Dns { .. } => MutationKind::Dns,
            Self::PacketSession { .. } => MutationKind::PacketSession,
            Self::DefaultRoutes { .. } => MutationKind::DefaultRoutes,
            Self::WfpMetadata { .. } => MutationKind::WfpMetadata,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MutationRecord {
    pub kind: MutationKind,
    pub state: MutationState,
    pub receipt: MutationReceipt,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagedDevice;

impl ManagedDevice {
    pub fn name(device_id: Uuid) -> String {
        format!("Mirrly-{}", &device_id.simple().to_string()[..12])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryJournal {
    pub schema_version: u32,
    pub generation: u64,
    pub phase: RecoveryPhase,
    pub operation_kind: Option<OperationKind>,
    pub operation_id: Option<Uuid>,
    pub engine_path: Option<PathBuf>,
    pub plan: Option<ValidatedTunnelPlan>,
    pub steps: Vec<MutationRecord>,
}

impl Default for RecoveryJournal {
    fn default() -> Self {
        Self::clean(0)
    }
}

impl RecoveryJournal {
    pub fn clean(generation: u64) -> Self {
        Self {
            schema_version: JOURNAL_SCHEMA_VERSION,
            generation,
            phase: RecoveryPhase::Clean,
            operation_kind: None,
            operation_id: None,
            engine_path: None,
            plan: None,
            steps: Vec::new(),
        }
    }

    pub fn adapter_receipt(&self) -> Option<&MutationReceipt> {
        self.steps
            .iter()
            .find_map(|step| (step.kind == MutationKind::WintunAdapter).then_some(&step.receipt))
    }

    pub fn validate(&self) -> Result<(), JournalError> {
        if self.schema_version != JOURNAL_SCHEMA_VERSION {
            return Err(JournalError::SchemaVersion(self.schema_version));
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum JournalError {
    #[error("journal IO error: {0}")]
    Io(#[from] io::Error),
    #[error("journal JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported journal schema version {0}")]
    SchemaVersion(u32),
    #[error("journal file too large")]
    TooLarge,
}

#[derive(Debug, Clone)]
pub struct JournalStore {
    path: PathBuf,
}

impl JournalStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load_or_clean(&self) -> Result<RecoveryJournal, JournalError> {
        if !self.path.exists() {
            return Ok(RecoveryJournal::clean(0));
        }
        let meta = fs::symlink_metadata(&self.path)?;
        if meta.len() > MAX_JOURNAL_BYTES {
            return Err(JournalError::TooLarge);
        }
        let file = File::open(&self.path)?;
        let mut reader = BufReader::new(file);
        let mut raw = String::new();
        reader.read_to_string(&mut raw)?;
        let parsed: RecoveryJournal = serde_json::from_str(&raw)?;
        parsed.validate()?;
        Ok(parsed)
    }

    pub fn save(&self, journal: &mut RecoveryJournal) -> Result<(), JournalError> {
        journal.schema_version = JOURNAL_SCHEMA_VERSION;
        journal.generation = journal.generation.saturating_add(1);
        let dir = self
            .path
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "journal path missing parent"))?;
        fs::create_dir_all(dir)?;
        let data = serde_json::to_vec_pretty(journal)?;
        let mut tmp = NamedTempFile::new_in(dir)?;
        tmp.write_all(&data)?;
        tmp.flush()?;
        tmp.persist(&self.path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn remove_if_clean(&self) -> Result<bool, JournalError> {
        if !self.path.exists() {
            return Ok(false);
        }
        let journal = self.load_or_clean()?;
        if journal.phase == RecoveryPhase::Clean {
            fs::remove_file(&self.path)?;
            return Ok(true);
        }
        Ok(false)
    }
}
