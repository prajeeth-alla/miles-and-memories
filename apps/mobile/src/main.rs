//! The entry point on iOS and on the desktop. Android enters at
//! `android_main` in the library.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    miles_and_memories::run_standalone()
}
