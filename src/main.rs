//! Lumina Builder — visual UI builder for the Lumina ecosystem.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> Result<(), Box<dyn std::error::Error>> {
    lumina_builder::run()
}
