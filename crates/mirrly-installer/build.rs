use std::{env, path::PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root");

    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_EMBED_PAYLOADS");
    if env::var_os("CARGO_FEATURE_EMBED_PAYLOADS").is_some() {
        let rel = workspace_root.join("target").join("release");
        println!("cargo:rerun-if-changed={}", rel.join("mirrly-proxy.exe").display());
        println!("cargo:rerun-if-changed={}", rel.join("mirrly-vpn-service.exe").display());
        println!("cargo:rerun-if-changed={}", rel.join("mirrly-proxy-uninstall.exe").display());
    }

    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/icon.ico");
    res.set("ProductName", "Mirrly TG Proxy Setup");
    res.set("FileDescription", "Mirrly TG Proxy Installer");
    res.set("CompanyName", "Mirrly");
    res.set_manifest(
        r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
    </application>
  </compatibility>
</assembly>"#,
    );
    res.compile().expect("compile installer resources");
}
