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

#[cfg(test)]
mod tests {
    use super::Assets;
    use gpui_kit::AssetSource;

    #[test]
    fn layers_the_funnel_over_the_default_icons() {
        let assets = Assets;
        assert!(assets.load("icons/funnel.svg").unwrap().is_some());
        assert!(assets.load("icons/search.svg").unwrap().is_some());

        let paths = assets.list("icons/").unwrap();
        assert!(paths.iter().any(|path| path == "icons/funnel.svg"));
        assert!(paths.iter().any(|path| path == "icons/search.svg"));
        assert!(!paths.iter().any(|path| path == "icons/funnel-plus.svg"));
    }
}
