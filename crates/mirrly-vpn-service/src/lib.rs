//! Privileged Windows VPN adapter, routing, DNS, and WFP Kill Switch service
//! for Mirrly TG Proxy MASQUE VPN.
//!
//! Portions of the Wintun, IP Helper, WFP, Named Pipe, and Recovery Journal
//! subsystems are derived from https://github.com/GeorgeXie2333/usque-app (MIT License).

pub mod auth;
pub mod ipc;
pub mod journal;
pub mod network;
pub mod packet_session;
pub mod plan;
pub mod server;
pub mod service_config;
pub mod state_security;
pub mod wfp;
pub mod wintun;
