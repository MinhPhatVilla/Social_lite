use std::env;
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=../../sociallite.ico");
    println!("cargo:rerun-if-changed=assets");
    if env::var("CARGO_CFG_TARGET_OS").unwrap_or_default() == "windows" {
        let mut res = winres::WindowsResource::new();
        res.set("ProductName", "Social Lite (Rust Edition)");
        res.set(
            "FileDescription",
            "Social Lite - 10 Web Apps (Rust & WebView2)",
        );
        res.set("LegalCopyright", "MIT License");
        if env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default() == "gnu" {
            // windres forwards winres's absolute -I path to the preprocessor
            // without quoting spaces. Use relative file names in OUT_DIR.
            let out_dir = env::var("OUT_DIR").unwrap();
            let out = Path::new(&out_dir);
            std::fs::copy("../../sociallite.ico", out.join("sociallite.ico")).unwrap();
            res.set_icon_with_id("sociallite.ico", "1");
            res.write_resource_file(out.join("resource.rc")).unwrap();
            let status = std::process::Command::new("windres")
                .current_dir(out)
                .args(["resource.rc", "resource.o"])
                .status()
                .expect("windres is required to embed the Social Lite icon");
            assert!(status.success(), "Could not compile Social Lite resources");
            println!(
                "cargo:rustc-link-arg-bins={}",
                out.join("resource.o").display()
            );
        } else {
            res.set_icon_with_id("../../sociallite.ico", "1");
            res.compile()
                .expect("Could not compile Social Lite resources");
        }
    }
}
