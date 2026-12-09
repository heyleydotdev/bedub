//! The kit's default icon bundle plus the catalogue icons Bedub draws.

use std::borrow::Cow;

use gpui_kit::assets::{icon_assets, Assets as DefaultAssets};
use gpui_kit::{AssetSource, Result, SharedString};

// The default bundle has no funnel, and the filters trigger needs one.
icon_assets!(ExtraIcons, [Funnel]);

/// The kit's default assets with Bedub's extras layered over them.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        DefaultAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = DefaultAssets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}
