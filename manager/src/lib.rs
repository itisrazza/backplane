//! Backplane's configuration UI, shown by the management VM.

use slint::{Image, ModelRc, VecModel};

slint::include_modules!();

/// Fills `manager` with the mockup's environments, until the UI gets real
/// ones from backplaned.
pub fn show_sample(manager: &Manager) {
    let legacy_pc = "Backplane Legacy PC (pc-i1440fx-10.0)";
    let environments = [
        ("Windows XP", "Running, Default"),
        ("Windows 2000", "Stopped"),
        ("Windows 7", "Stopped"),
        ("Ubuntu 10.04", "Stopped"),
        ("Proxy VM", "Running"),
    ]
    .map(|(name, status)| Environment {
        name: name.into(),
        status: status.into(),
        machine: legacy_pc.into(),
        icon: Image::default(),
    });
    manager.set_environments(ModelRc::new(VecModel::from(environments.to_vec())));
    manager.set_clock("21:38".into());
}
