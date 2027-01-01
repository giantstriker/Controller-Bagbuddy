// 构建脚本入口：在 Windows 平台下为可执行文件嵌入图标、版本元数据与 DPI 清单。
fn main() {
    // 仅在 Windows 构建目标下执行资源编译逻辑。
    #[cfg(windows)]
    {
        // 当应用图标文件变更时触发 Cargo 重新运行构建脚本。
        println!("cargo:rerun-if-changed=backpack_tool.ico");
        // 当 UAC/DPI 清单文件变更时触发 Cargo 重新运行构建脚本。
        println!("cargo:rerun-if-changed=app.manifest");
        // 当强制嵌入管理员清单环境变量变更时触发重新构建。
        println!("cargo:rerun-if-env-changed=BAGBUDDY_EMBED_ADMIN_MANIFEST");

        // 创建 Windows 资源编译器实例。
        let mut res = winresource::WindowsResource::new();
        // 设置可执行文件的应用图标路径。
        res.set_icon("backpack_tool.ico");
        // 设置版本信息中的产品名称。
        res.set("ProductName", "Controller Bagbuddy");
        // 设置版本信息中的文件描述。
        res.set("FileDescription", "Controller Bagbuddy");
        // 设置版本信息中的原始文件名。
        res.set("OriginalFilename", "Controller-Bagbuddy.exe");

        // 读取当前构建配置名称（debug 或 release）。
        let profile = std::env::var("PROFILE").unwrap_or_default();
        // 检查是否显式要求在清单中硬编码 requireAdministrator。
        let force_admin_manifest = std::env::var("BAGBUDDY_EMBED_ADMIN_MANIFEST")
            // 将 "1" 或 "true" 视为开启开关。
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            // 未设置环境变量时默认关闭，以便 CLI/JSON-RPC 无需 UAC 即可运行。
            .unwrap_or(false);

        // 仅在 release 配置下嵌入清单，避免 debug 测试进程受额外清单影响。
        if profile == "release" {
            // 若显式要求强制管理员清单，则直接嵌入仓库中的 app.manifest。
            if force_admin_manifest {
                // 使用仓库内置的 requireAdministrator + PerMonitorV2 清单文件。
                res.set_manifest_file("app.manifest");
            } else {
                // 默认嵌入 asInvoker + PerMonitorV2 DPI 感知清单：
                // CLI/JSON-RPC 模式可直接在普通权限下运行，GUI 模式则由运行时 ensure_admin() 自动提权。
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

        // 编译并链接 Windows 资源；若工具链缺少资源编译器则仅输出警告不中断构建。
        if let Err(e) = res.compile() {
            // 向 Cargo 报告资源编译被跳过的原因。
            println!("cargo:warning=winresource skipped: {e}");
        }
    }
}
