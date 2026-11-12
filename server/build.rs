//! Build script for `rustforge-server`.
//!
//! Embeds the official RustForge icon and the Windows version information
//! into the executable. The icon is generated from `assets/logo.jpg` by
//! `scripts/make_icon.ps1` and committed to the repository, so the Windows
//! build never depends on that script.

fn main() {
    println!("cargo:rerun-if-changed=../assets/rustforge.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(target_os = "windows")]
    {
        let mut resource = winres::WindowsResource::new();
        resource.set_icon("../assets/rustforge.ico");
        resource.set("ProductName", "RustForge AI");
        resource.set(
            "FileDescription",
            "RustForge AI server - OpenAI compatible gateway, MCP tool engine and scheduler",
        );
        resource.set("CompanyName", "INDUS Web Agency");
        resource.set(
            "LegalCopyright",
            "Copyright (c) 2026 RustForge AI contributors",
        );
        resource.set("InternalName", "rustforge-server");
        resource.set("OriginalFilename", "rustforge-server.exe");
        resource.set("ProductVersion", "0.1.0.0");
        resource.set("FileVersion", "0.1.0.0");
        resource
            .compile()
            .expect("failed to embed the RustForge icon into rustforge-server.exe");

        // The GNU linker only pulls archive members that are actually
        // referenced, and nothing references the resource object. Passing the
        // object file explicitly keeps the icon and the version information in
        // the executable on the GNU toolchain.
        #[cfg(target_env = "gnu")]
        {
            let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR is not set");
            println!(
                "cargo:rustc-link-arg={}/resource.o",
                out_dir.replace('\\', "/")
            );
        }
    }
}
