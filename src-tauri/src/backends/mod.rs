//! Backend factories. Real implementations live in the submodules (WP2).

use crate::backend::mock::MockBackend;
use crate::backend::Backend;
use crate::model::Settings;

pub mod dynlight;
pub mod nzxt;
pub mod openrgb;

/// Build the backend set. `mock` replaces every real backend (`--mock` flag).
pub fn create_backends(settings: &Settings, mock: bool) -> Vec<Box<dyn Backend>> {
    if mock {
        return vec![Box::new(MockBackend::demo())];
    }
    vec![
        Box::new(openrgb::OpenRgbBackend::new(settings.openrgb.clone())),
        Box::new(dynlight::DynLightBackend::new()),
        Box::new(nzxt::NzxtBackend::new()),
    ]
}
