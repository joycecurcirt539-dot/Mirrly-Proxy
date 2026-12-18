pub struct PayloadBundle {
    pub proxy_exe: &'static [u8],
    pub vpn_service_exe: &'static [u8],
    pub uninstaller_exe: &'static [u8],
    pub wintun_dll: &'static [u8],
}

#[cfg(feature = "embed-payloads")]
pub fn payloads() -> PayloadBundle {
    PayloadBundle {
        proxy_exe: include_bytes!("../../../target/release/mirrly-proxy.exe"),
        vpn_service_exe: include_bytes!("../../../target/release/mirrly-vpn-service.exe"),
        uninstaller_exe: include_bytes!("../../../target/release/mirrly-proxy-uninstall.exe"),
        wintun_dll: include_bytes!("../../../third_party/wintun-0.14.1/wintun/bin/amd64/wintun.dll"),
    }
}

#[cfg(not(feature = "embed-payloads"))]
pub fn payloads() -> PayloadBundle {
    PayloadBundle {
        proxy_exe: &[],
        vpn_service_exe: &[],
        uninstaller_exe: &[],
        wintun_dll: &[],
    }
}
