fn main() -> Result<(), Box<dyn std::error::Error>> {
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent-light".into()),
    )?;
    // The public servers are for few people only: docs/adr/0008-search-and-routes.md.
    let settings = [
        ("MM_API_URL", ""),
        ("MM_SEARCH_URL", "https://photon.komoot.io"),
        ("MM_ROUTE_URL", "https://routing.openstreetmap.de"),
        ("MM_GIT_SHA", "local"),
        ("MM_BUILD_NUMBER", "0"),
    ];
    for (name, fallback) in settings {
        println!("cargo:rerun-if-env-changed={name}");
        println!("cargo:rustc-env={name}={}", std::env::var(name).unwrap_or_else(|_| fallback.into()));
    }
    // Codes and sessions must not cross a network in the clear. An emulator
    // calls its PC 10.0.2.2.
    let local = ["http://127.0.0.1:", "http://localhost:", "http://10.0.2.2:"];
    for name in ["MM_API_URL", "MM_SEARCH_URL", "MM_ROUTE_URL"] {
        let server = std::env::var(name).unwrap_or_default();
        if !server.is_empty() && !server.starts_with("https://") && !local.iter().any(|start| server.starts_with(start))
        {
            return Err(format!("{name} has to start with https://").into());
        }
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // Smaller, with nothing left out: functions with the same code become
        // one, and the table of addresses to adjust is packed. Android reads
        // that since version 6.
        println!("cargo:rustc-link-arg-cdylib=-Wl,--icf=all");
        println!("cargo:rustc-link-arg-cdylib=-Wl,--pack-dyn-relocs=android");
    }
    Ok(())
}
