use std::rc::Rc;

use gpui_kit::component::theme::{Theme, ThemeConfig};
use gpui_kit::App;

/// Bedub's dark palette. Raw colors belong in a theme definition, never in views.
///
/// `#171717`, `#262626` and `#e5e5e5` are Tailwind neutral-900/800/200.
/// `#1f1f1f` and `#333333` are neutral-850 and neutral-750, which Tailwind
/// lacks: half-way mixes of 800+900 and 700+800.
/// `caret` and `selection` are pinned to the kit's dark defaults because both
/// otherwise derive from `primary`, which is near-black here.
const DARK: &str = r##"{
  "name": "Bedub Dark",
  "mode": "dark",
  "colors": {
    "background": "#171717",
    "foreground": "#e5e5e5",
    "border": "#ffffff0d",
    "muted.background": "#1f1f1f",
    "popover.background": "#262626",
    "primary.background": "#262626",
    "primary.hover.background": "#333333",
    "primary.active.background": "#333333",
    "primary.foreground": "#e5e5e5",
    "caret": "neutral-50",
    "selection.background": "blue-700",
    "sidebar.background": "#1f1f1f",
    "title_bar.background": "#1f1f1f",
    "status_bar.background": "#1f1f1f"
  }
}"##;

/// Installs Bedub's palette and its dark mode at startup.
pub fn init(cx: &mut App) {
    let config: ThemeConfig = serde_json::from_str(DARK).expect("parse Bedub theme");
    Theme::update(cx, |theme| theme.apply_config(&Rc::new(config)));
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::theme::try_parse_color;

    use super::*;

    #[test]
    fn dark_config_resolves_every_bedub_role() {
        let config: ThemeConfig = serde_json::from_str(DARK).unwrap();
        let mut theme = Theme::default();
        theme.apply_config(&Rc::new(config));

        let color = |hex| try_parse_color(hex).unwrap();
        assert_eq!(theme.background, color("#171717"));
        assert_eq!(theme.foreground, color("#e5e5e5"));
        assert_eq!(theme.border, color("#ffffff0d"));
        assert_eq!(theme.muted, color("#1f1f1f"));
        assert_eq!(theme.popover, color("#262626"));
        assert_eq!(theme.primary, color("#262626"));
        assert_eq!(theme.primary_foreground, color("#e5e5e5"));
        assert_eq!(theme.primary_hover, color("#333333"));
        assert_eq!(theme.primary_active, color("#333333"));
        assert_eq!(theme.caret, color("neutral-50"));
        assert_eq!(theme.selection, color("blue-700").opacity(0.3));
        assert_eq!(theme.sidebar, color("#1f1f1f"));
        assert_eq!(theme.title_bar, color("#1f1f1f"));
        assert_eq!(theme.status_bar, color("#1f1f1f"));
    }
}
