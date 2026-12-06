fn main() {
    println!("cargo:rerun-if-changed=assets/sal.rc");
    println!("cargo:rerun-if-changed=assets/sal.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/sal.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("Embed the SAL icon");
    }
}
