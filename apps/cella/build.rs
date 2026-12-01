//! Windows only: embed the app icon and version info (VERSIONINFO) into `cella.exe`, so it
//! shows in Explorer, the taskbar, the Start menu and Alt-Tab.
//!
//! On every other target this does nothing. A missing resource compiler is a warning, so a
//! cross-compile from macOS or Linux still links, unless `CELLA_REQUIRE_WINRES=1` turns it into
//! an error (for release builds).

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets/app-icon/cella.ico");
    println!("cargo:rerun-if-env-changed=CELLA_REQUIRE_WINRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let first = match resource().compile() {
        Ok(()) => return,
        Err(e) => e,
    };
    // The SDK is not always where the resource crate expects it (a kit rooted on another drive, a
    // build environment with no SDK variables set): ask the registry ourselves, hand the compiler's
    // own directory over, and try once more.
    if let Some(toolkit) = sdk_bin_dir() {
        let mut retry = resource();
        retry.set_toolkit_path(&toolkit);
        if retry.compile().is_ok() {
            return;
        }
    }
    // A release build must carry the icon and the version block; a developer build only warns, so
    // a cross-compile without a resource compiler still links.
    if std::env::var_os("CELLA_REQUIRE_WINRES").is_some() {
        eprintln!("embedding Windows resources failed: {first}");
        std::process::exit(1);
    }
    println!("cargo:warning=cella.exe built without icon/version resources: {first}");
}

fn resource() -> winresource::WindowsResource {
    let mut res = winresource::WindowsResource::new();
    res.set_icon("../../assets/app-icon/cella.ico")
        .set("ProductName", "Cella")
        .set("FileDescription", "Cella spreadsheet")
        .set("CompanyName", "Matt-qwq")
        .set("LegalCopyright", "Copyright (c) the Cella authors. MIT OR Apache-2.0.")
        .set("OriginalFilename", "cella.exe")
        .set("InternalName", "cella");
    res
}

/// The SDK's `bin` directory for this target's architecture, when `rc.exe` is in it: from
/// `WindowsSdkDir`/`WindowsSdkVersion` first, then the `Installed Roots` registry key (which is what
/// the resource crate reads too, but it does not always find it). Newest versioned kit first, then
/// the flat `bin\<arch>` layout older kits used.
fn sdk_bin_dir() -> Option<String> {
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };
    let mut roots: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("WindowsSdkDir") {
        roots.push(std::path::PathBuf::from(dir));
    }
    for key in ["KitsRoot10", "KitsRoot81"] {
        if let Some(dir) = registry_value(key) {
            roots.push(std::path::PathBuf::from(dir));
        }
    }
    for root in roots {
        let bin = root.join("bin");
        let mut versions: Vec<String> = std::fs::read_dir(&bin)
            .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|name| name.starts_with("10.")).collect())
            .unwrap_or_default();
        versions.sort();
        for version in versions.iter().rev() {
            let dir = bin.join(version).join(arch);
            if dir.join("rc.exe").is_file() {
                return Some(dir.to_string_lossy().into_owned());
            }
        }
        let flat = bin.join(arch);
        if flat.join("rc.exe").is_file() {
            return Some(flat.to_string_lossy().into_owned());
        }
    }
    None
}

/// One value from `HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots`, read through `reg` so
/// the build needs no Windows API crate.
fn registry_value(name: &str) -> Option<String> {
    let out = std::process::Command::new("reg").args(["query", r"HKLM\SOFTWARE\Microsoft\Windows Kits\Installed Roots", "/v", name]).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // The line is `    Name    REG_SZ    D:\Windows Kits\10\` — and that path has a space in it,
    // so the value is what follows the type, not the last whitespace-separated token.
    let rest = text.split_once("REG_SZ").or_else(|| text.split_once("REG_EXPAND_SZ"))?.1;
    let value = rest.trim().to_string();
    if value.is_empty() { None } else { Some(value) }
}
