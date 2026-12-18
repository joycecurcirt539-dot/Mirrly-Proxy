//! Length-prefixed JSON IPC protocol over Windows Named Pipes for MirrlyVpnService.

use std::{
    io,
    net::{IpAddr, SocketAddr},
};

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use uuid::Uuid;

pub const PIPE_NAME: &str = r"\\.\pipe\mirrly-vpn-service-v1";
pub const SERVICE_NAME: &str = "MirrlyVpnService";
pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_IPC_FRAME_BYTES: usize = 256 * 1024;
pub const DEFAULT_PACKET_RING_CAPACITY: u32 = 4 * 1024 * 1024;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PacketSessionHandles {
    pub mapping_handle: u64,
    pub engine_to_agent_event_handle: u64,
    pub agent_to_engine_event_handle: u64,
    pub shutdown_event_handle: u64,
    pub ring_capacity: u32,
    pub layout_version: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TunnelPlanDto {
    pub profile_id: Uuid,
    pub endpoint: SocketAddr,
    pub endpoint_candidates: Vec<SocketAddr>,
    pub control_api_candidates: Vec<SocketAddr>,
    pub mtu: u16,
    pub dns_servers: Vec<IpAddr>,
    pub split_exclusions: Vec<IpNet>,
    pub allow_lan: bool,
    pub kill_switch: bool,
    pub split_dns: bool,
    pub assigned_ipv4: Option<IpNet>,
    pub assigned_ipv6: Option<IpNet>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PhysicalNetworkDto {
    pub interface_luid: u64,
    pub interface_index: u32,
    pub dns_servers: Vec<IpAddr>,
    pub address_family_mask: u8,
    pub route_fingerprint: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ServiceRequest {
    Ping {
        protocol_version: u32,
    },
    GetState,
    PrepareAndStart {
        protocol_version: u32,
        operation_id: Uuid,
        plan: TunnelPlanDto,
        ring_capacity: u32,
    },
    ApplyNetworkConfig {
        operation_id: Uuid,
        plan: TunnelPlanDto,
    },
    TearDown {
        operation_id: Option<Uuid>,
    },
    InspectPhysicalNetwork {
        target: SocketAddr,
    },
    RecoverStale,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ServiceResponse {
    Pong {
        protocol_version: u32,
        service_pid: u32,
        phase: String,
    },
    State {
        phase: String,
        operation_id: Option<Uuid>,
        adapter_luid: Option<u64>,
    },
    PacketSession {
        operation_id: Uuid,
        handles: PacketSessionHandles,
        adapter_luid: u64,
        adapter_name: String,
    },
    Applied {
        operation_id: Uuid,
        adapter_luid: u64,
    },
    PhysicalNetwork(PhysicalNetworkDto),
    TornDown,
    Recovered {
        cleaned: bool,
        detail: String,
    },
    Error {
        code: String,
        message: String,
    },
}

pub async fn write_frame<W, T>(writer: &mut W, msg: &T) -> io::Result<()>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let encoded = serde_json::to_vec(msg).map_err(io::Error::other)?;
    if encoded.len() > MAX_IPC_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "IPC frame exceeds maximum size",
        ));
    }
    let len = encoded.len() as u32;
    writer.write_all(&len.to_le_bytes()).await?;
    writer.write_all(&encoded).await?;
    writer.flush().await
}

pub async fn read_frame<R, T>(reader: &mut R) -> io::Result<T>
where
    R: AsyncRead + Unpin,
    T: for<'de> Deserialize<'de>,
{
    let mut len_buf = [0_u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_IPC_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Invalid IPC frame length {len}"),
        ));
    }
    let mut payload = vec![0_u8; len];
    reader.read_exact(&mut payload).await?;
    serde_json::from_slice(&payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}
