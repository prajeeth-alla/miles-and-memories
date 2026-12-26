fn main() -> Result<(), Box<dyn std::error::Error>> {
    slint_build::compile_with_config(
        "ui/app.slint",
        slint_build::CompilerConfiguration::new().with_style("fluent-light".into()),
    )?;
    for (name, fallback) in [("MM_API_URL", ""), ("MM_GIT_SHA", "local"), ("MM_BUILD_NUMBER", "0")] {
        println!("cargo:rerun-if-env-changed={name}");
        println!("cargo:rustc-env={name}={}", std::env::var(name).unwrap_or_else(|_| fallback.into()));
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
