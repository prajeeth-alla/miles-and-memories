fn main() {
    // The migrations are compiled in, and a new one changes no Rust file.
    println!("cargo:rerun-if-changed=migrations");
}
