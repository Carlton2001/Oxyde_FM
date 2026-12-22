//! Build script of the helper executables. The package of each one compiles the icon they
//! share into its own program. Oxyde's build script alone copies PDFium next to them.
fn main() {
    // Relative to the package being built.
    println!("cargo:rerun-if-changed=../../assets/windows/worker.rc");
    println!("cargo:rerun-if-changed=../../assets/icons/worker.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for(
            "../../assets/windows/worker.rc",
            [env!("CARGO_PKG_NAME")],
            embed_resource::NONE,
        )
        .manifest_required()
        .unwrap();
    }
}
