//! Validated MASQUE tunnel plan shared between desktop engine and Windows VPN service.

use std::net::{IpAddr, SocketAddr};

use ipnet::IpNet;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::ipc::TunnelPlanDto;

pub const MAX_DNS_SERVERS: usize = 8;
pub const MAX_SPLIT_EXCLUSIONS: usize = 256;
pub const MAX_ENDPOINT_CANDIDATES: usize = 16;
pub const MAX_CONTROL_API_CANDIDATES: usize = 16;
pub const MIN_MTU: u16 = 1280;
pub const MAX_MTU: u16 = 9000;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ValidatedTunnelPlan {
    pub profile_id: Uuid,
    pub endpoint: SocketAddr,
    pub endpoint_candidates: Vec<SocketAddr>,
    #[serde(default)]
    pub control_api_candidates: Vec<SocketAddr>,
    pub mtu: u16,
    pub dns_servers: Vec<IpAddr>,
    pub split_exclusions: Vec<IpNet>,
    pub allow_lan: bool,
    pub kill_switch: bool,
    #[serde(default)]
    pub split_dns: bool,
    pub assigned_ipv4: Option<IpNet>,
    pub assigned_ipv6: Option<IpNet>,
    #[serde(default)]
    pub vpn_chain: bool,
    #[serde(default)]
    pub defer_network_configuration: bool,
}

#[derive(Debug, Error)]
pub enum PlanError {
    #[error("profile ID cannot be nil")]
    ProfileId,
    #[error("endpoint address or port is invalid")]
    Endpoint,
    #[error("too many endpoint candidates ({0})")]
    EndpointCandidateCount(usize),
    #[error("control API candidates cannot be empty or invalid")]
    ControlApiCandidates,
    #[error("MTU {0} is out of valid range {MIN_MTU}..={MAX_MTU}")]
    Mtu(u16),
    #[error("at least one and at most {MAX_DNS_SERVERS} DNS servers are required (got {0})")]
    DnsCount(usize),
    #[error("too many split exclusions ({0})")]
    ExclusionCount(usize),
    #[error("split exclusions must not include default 0.0.0.0/0 or ::/0 routes")]
    DefaultRouteExclusion,
    #[error("assigned IPv4 and/or IPv6 tunnel address is required")]
    MissingAssignment,
    #[error("assigned tunnel IP must be a host address and not unspecified/loopback/multicast")]
    InvalidAssignment,
    #[error("DNS server family does not match any assigned tunnel address family")]
    DnsFamilyUnavailable,
}

impl ValidatedTunnelPlan {
    pub fn from_dto(dto: TunnelPlanDto) -> Result<Self, PlanError> {
        if dto.profile_id.is_nil() {
            return Err(PlanError::ProfileId);
        }
        validate_socket(dto.endpoint)?;

        let mut endpoint_candidates = if dto.endpoint_candidates.is_empty() {
            vec![dto.endpoint]
        } else {
            dto.endpoint_candidates
        };
        if !endpoint_candidates.contains(&dto.endpoint) {
            endpoint_candidates.insert(0, dto.endpoint);
        }
        endpoint_candidates.sort();
        endpoint_candidates.dedup();
        if endpoint_candidates.len() > MAX_ENDPOINT_CANDIDATES {
            return Err(PlanError::EndpointCandidateCount(endpoint_candidates.len()));
        }
        for &c in &endpoint_candidates {
            validate_socket(c)?;
        }

        let mut control_api_candidates = dto.control_api_candidates;
        control_api_candidates.sort();
        control_api_candidates.dedup();
        if control_api_candidates.is_empty() || control_api_candidates.len() > MAX_CONTROL_API_CANDIDATES {
            return Err(PlanError::ControlApiCandidates);
        }
        for &c in &control_api_candidates {
            validate_socket(c)?;
        }

        if !(MIN_MTU..=MAX_MTU).contains(&dto.mtu) {
            return Err(PlanError::Mtu(dto.mtu));
        }

        if dto.dns_servers.is_empty() || dto.dns_servers.len() > MAX_DNS_SERVERS {
            return Err(PlanError::DnsCount(dto.dns_servers.len()));
        }

        if dto.split_exclusions.len() > MAX_SPLIT_EXCLUSIONS {
            return Err(PlanError::ExclusionCount(dto.split_exclusions.len()));
        }
        let mut split_exclusions = dto.split_exclusions;
        if split_exclusions.iter().any(|n| n.prefix_len() == 0) {
            return Err(PlanError::DefaultRouteExclusion);
        }
        split_exclusions.sort();
        split_exclusions.dedup();

        if dto.assigned_ipv4.is_none() && dto.assigned_ipv6.is_none() {
            return Err(PlanError::MissingAssignment);
        }
        if let Some(v4) = dto.assigned_ipv4 {
            if !matches!(v4, IpNet::V4(_)) || !is_usable_tunnel_ip(v4.addr()) {
                return Err(PlanError::InvalidAssignment);
            }
        }
        if let Some(v6) = dto.assigned_ipv6 {
            if !matches!(v6, IpNet::V6(_)) || !is_usable_tunnel_ip(v6.addr()) {
                return Err(PlanError::InvalidAssignment);
            }
        }

        let has_matching_dns = dto.dns_servers.iter().any(|dns| {
            (dns.is_ipv4() && dto.assigned_ipv4.is_some())
                || (dns.is_ipv6() && dto.assigned_ipv6.is_some())
        });
        if !has_matching_dns {
            return Err(PlanError::DnsFamilyUnavailable);
        }

        Ok(Self {
            profile_id: dto.profile_id,
            endpoint: dto.endpoint,
            endpoint_candidates,
            control_api_candidates,
            mtu: dto.mtu,
            dns_servers: dto.dns_servers,
            split_exclusions,
            allow_lan: dto.allow_lan,
            kill_switch: dto.kill_switch,
            split_dns: dto.split_dns,
            assigned_ipv4: dto.assigned_ipv4,
            assigned_ipv6: dto.assigned_ipv6,
            vpn_chain: false,
            defer_network_configuration: false,
        })
    }
}

fn validate_socket(addr: SocketAddr) -> Result<(), PlanError> {
    if addr.port() == 0
        || addr.ip().is_unspecified()
        || addr.ip().is_multicast()
    {
        return Err(PlanError::Endpoint);
    }
    Ok(())
}

fn is_usable_tunnel_ip(ip: IpAddr) -> bool {
    !ip.is_unspecified() && !ip.is_loopback() && !ip.is_multicast()
}
