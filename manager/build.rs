fn main() -> Result<(), slint_build::CompileError> {
    // The VM has no fonts of its own, so glyphs are rendered at build time.
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config("ui/manager.slint", config)
}
