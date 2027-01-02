//! The kit's default icon bundle plus Bedub's icons and logo.

use std::borrow::Cow;

use gpui_kit::assets::{icon_assets, Assets as DefaultAssets};
use gpui_kit::{AssetSource, Result, SharedString};

// The default bundle lacks icons Bedub draws: the Filters trigger, Export action
// and Script-line row controls.
icon_assets!(ExtraIcons, [Funnel, Download, AudioLines, Maximize2]);

/// Asset path of Bedub's full-colour logo image.
pub const LOGO_PATH: &str = "logo.svg";

const LOGO: &[u8] = include_bytes!("../assets/logo.svg");

/// The kit's default assets with Bedub's extras layered over them.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_PATH {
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
        if LOGO_PATH.starts_with(path) {
            paths.push(LOGO_PATH.into());
        }
        paths.sort();
        paths.dedup();
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::{Assets, LOGO_PATH};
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
            Assets.load(LOGO_PATH).unwrap().unwrap().as_ref(),
            include_bytes!("../assets/logo.svg")
        );
        assert!(Assets
            .list("")
            .unwrap()
            .iter()
            .any(|path| path == LOGO_PATH));
    }

    #[test]
    fn bundled_ico_has_nine_windows_sizes_in_the_expected_encoding() {
        let ico = include_bytes!("../assets/logo.ico");
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 9, 0], "an ICO with nine frames");
        let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
        let mut sizes = Vec::new();
        for index in 0..count {
            let entry = &ico[6 + index * 16..6 + (index + 1) * 16];
            let width = entry[0];
            let height = entry[1];
            let bytes = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
            let offset = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
            assert_eq!(width, height, "frame {index} is square");
            assert!(
                offset
                    .checked_add(bytes)
                    .is_some_and(|end| end <= ico.len()),
                "frame {index} lies inside the file"
            );
            let frame = &ico[offset..offset + bytes];
            sizes.push(if width == 0 { 256 } else { usize::from(width) });
            if width == 0 {
                assert!(
                    frame.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]),
                    "the 256px frame is PNG"
                );
            } else {
                assert_eq!(
                    u32::from_le_bytes(frame[0..4].try_into().unwrap()),
                    40,
                    "frame {index} has a BITMAPINFOHEADER"
                );
                assert_eq!(
                    i32::from_le_bytes(frame[4..8].try_into().unwrap()),
                    i32::from(width),
                    "frame {index} width"
                );
                assert_eq!(
                    i32::from_le_bytes(frame[8..12].try_into().unwrap()),
                    i32::from(width) * 2,
                    "frame {index} height includes the mask"
                );
                assert_eq!(
                    u16::from_le_bytes(frame[12..14].try_into().unwrap()),
                    1,
                    "frame {index} has one plane"
                );
                assert_eq!(
                    u16::from_le_bytes(frame[14..16].try_into().unwrap()),
                    32,
                    "frame {index} is 32-bit"
                );
                assert_eq!(
                    u32::from_le_bytes(frame[16..20].try_into().unwrap()),
                    0,
                    "frame {index} is uncompressed"
                );
            }
        }
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 128, 256]);
    }
}
