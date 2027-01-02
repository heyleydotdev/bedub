//! The kit's default icon bundle plus Bedub's icons and logo.

use std::borrow::Cow;

use gpui_kit::assets::{icon_assets, Assets as DefaultAssets};
use gpui_kit::{AssetSource, Result, SharedString};

// The default bundle lacks icons Bedub draws: the Filters trigger, Export action
// and Script-line row controls.
icon_assets!(ExtraIcons, [Funnel, Download, AudioLines, Maximize2]);

const LOGO: &[u8] = include_bytes!("../assets/logo.svg");

/// The kit's default assets with Bedub's extras layered over them.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == "logo.svg" {
            return Ok(Some(Cow::Borrowed(LOGO)));
        }
        if let Some(bytes) = ExtraIcons.load(path)? {
            return Ok(Some(bytes));
        }
        DefaultAssets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = DefaultAssets.list(path)?;
        paths.extend(ExtraIcons.list(path)?);
        if "logo.svg".starts_with(path) {
            paths.push("logo.svg".into());
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::Assets;
    use gpui_kit::assets::Assets as DefaultAssets;
    use gpui_kit::AssetSource;

    #[test]
    fn layers_the_extra_icons_over_the_default_icons() {
        let defaults = DefaultAssets.list("icons/").unwrap();
        let paths = Assets.list("icons/").unwrap();

        let mut expected = defaults.clone();
        expected.push("icons/audio-lines.svg".into());
        expected.push("icons/download.svg".into());
        expected.push("icons/funnel.svg".into());
        expected.push("icons/maximize-2.svg".into());
        expected.sort();
        expected.dedup();
        assert_eq!(paths, expected, "the extras are the only additions");

        for path in defaults {
            assert!(
                Assets.load(&path).unwrap().is_some(),
                "{path} still loads through the layered source"
            );
        }
    }

    #[test]
    fn serves_the_full_colour_logo_to_images() {
        assert_eq!(
            Assets.load("logo.svg").unwrap().unwrap().as_ref(),
            include_bytes!("../assets/logo.svg")
        );
        assert!(Assets
            .list("")
            .unwrap()
            .iter()
            .any(|path| path == "logo.svg"));
    }
}
