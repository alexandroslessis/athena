//! `athena-acp.exe`'s Windows resources (CP9.5): the app icon and a VERSIONINFO block, so Task
//! Manager and the file's Properties show "Athena editor agent" and the version. The script is
//! the app's (`crates/native/build_resource.rs`), included so both exes are described alike.

include!("../native/build_resource.rs");

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=../native/build_resource.rs");
        println!("cargo:rerun-if-changed=../native/assets/athena/athena.ico");
        let script = write_resource_script("Athena editor agent", "athena-acp.exe");
        embed_resource::compile_for(script, ["athena-acp"], embed_resource::NONE)
            .manifest_required()
            .expect("embedding the icon and version");
    }
}
