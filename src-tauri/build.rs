fn main() {
    // Rebuild otomatis kalau file migrasi berubah
    println!("cargo:rerun-if-changed=migrations");
    tauri_build::build()
}
