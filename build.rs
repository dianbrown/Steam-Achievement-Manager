fn main() {
    println!("cargo:rerun-if-changed=assets/sam.rc");
    println!("cargo:rerun-if-changed=assets/sam.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/sam.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("Embed the SAM icon");
    }
}
