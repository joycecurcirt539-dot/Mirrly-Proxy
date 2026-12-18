fn main() {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/icons/icon.ico");
    res.set("ProductName", "Mirrly TG Proxy Uninstaller");
    res.set("FileDescription", "Mirrly TG Proxy Uninstaller");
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
    res.compile().expect("compile uninstaller resources");
}
