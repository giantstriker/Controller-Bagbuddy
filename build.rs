//! Build script: embeds Windows icon, version metadata, and DPI/UAC manifest.

fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=backpack_tool.ico");
        println!("cargo:rerun-if-changed=app.manifest");
        println!("cargo:rerun-if-env-changed=BAGBUDDY_EMBED_ADMIN_MANIFEST");

        let mut res = winresource::WindowsResource::new();
        res.set_icon("backpack_tool.ico");
        res.set("ProductName", "Controller Bagbuddy");
        res.set("FileDescription", "Controller Bagbuddy");
        res.set("OriginalFilename", "Controller-Bagbuddy.exe");

        let profile = std::env::var("PROFILE").unwrap_or_default();
        let force_admin_manifest = std::env::var("BAGBUDDY_EMBED_ADMIN_MANIFEST")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        // Only embed a manifest in release builds so debug test binaries are unaffected.
        if profile == "release" {
            if force_admin_manifest {
                res.set_manifest_file("app.manifest");
            } else {
                // Default to `asInvoker` + PerMonitorV2 instead of `requireAdministrator` so
                // CLI/JSON-RPC modes work unprivileged while GUI mode self-elevates via ensure_admin().
                res.set_manifest(
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0" xmlns:asmv3="urn:schemas-microsoft-com:asm.v3">
  <assemblyIdentity version="2.0.0.0" processorArchitecture="*" name="GundamSlave.ControllerBagbuddy" type="win32"/>
  <description>Controller Bagbuddy</description>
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
      <supportedOS Id="{1f676c76-80e1-4239-95bb-83d0f6d0da78}"/>
      <supportedOS Id="{4a2f28e3-53b9-4441-ba9c-d69d4a4a6e38}"/>
    </application>
  </compatibility>
  <asmv3:application>
    <asmv3:windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2, PerMonitor</dpiAwareness>
    </asmv3:windowsSettings>
  </asmv3:application>
</assembly>"#,
                );
            }
        }

        if let Err(e) = res.compile() {
            println!("cargo:warning=winresource skipped: {e}");
        }
    }
}
