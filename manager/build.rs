fn main() -> Result<(), slint_build::CompileError> {
    // SAFETY: the build script runs no other threads that could read the
    // environment while it changes.
    unsafe {
        std::env::set_var("SLINT_ENABLE_EXPERIMENTAL_FEATURES", "custom-mouse-cursor");
    }
    // The VM has no fonts of its own, so glyphs are rendered at build time.
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedForSoftwareRenderer);
    slint_build::compile_with_config("ui/manager.slint", config)
}
