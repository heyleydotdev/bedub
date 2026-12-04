use gpui_kit::component::theme::{try_parse_color, Theme, ThemeColor, ThemeMode};
use gpui_kit::{px, App};

/// Installs Bedub's dark palette, type scale and control chrome at startup.
pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, apply);
}

/// Replaces the roles Bedub overrides; every other role keeps the kit's dark default.
fn apply(theme: &mut Theme) {
    theme.colors = *ThemeColor::dark();
    theme.font_size = px(15.);
    // While `focus_ring` is on, the kit paints a 3px ring at a fixed 50% alpha;
    // off, a control shows a 1px line in `ring`, keeping the alpha this theme
    // tunes instead.
    theme.focus_ring = false;

    let color = |name: &str| try_parse_color(name).expect("known theme colour");
    theme.background = color("neutral-900");
    theme.foreground = color("neutral-200");
    theme.muted_foreground = color("neutral-400");
    theme.border = color("#ffffff0d");
    theme.muted = color("neutral-800");
    theme.accent = color("neutral-700");
    theme.secondary = color("#1f1f1f"); // 850
    theme.secondary_active = color("#404040");
    theme.popover = color("neutral-800");
    let primary = color("neutral-700");
    let primary_hover = color("#333333"); // 750
    let primary_foreground = theme.foreground;
    theme.primary = primary;
    theme.primary_hover = primary_hover;
    theme.primary_active = primary_hover;
    theme.primary_foreground = primary_foreground;
    // Color edits do not recompute derived tokens, and the kit derives the
    // primary button from its white primary. Set the button tokens too.
    theme.button_primary = primary;
    theme.button_primary_hover = primary_hover;
    theme.button_primary_active = primary_hover;
    theme.button_primary_foreground = primary_foreground;
    theme.ring = color("#d4d4d459");
    // The kit paints the title bar's close mark with this on hover; keep it dark
    // over the red hover surface instead of the kit's red-600. It also tints
    // Danger tags as their foreground; Bedub draws none.
    theme.danger_foreground = color("neutral-900");
    theme.caret = color("neutral-50");
    theme.selection = color("blue-500").opacity(0.5);
    theme.sidebar = color("#1f1f1f");
    theme.title_bar = color("#1f1f1f");
    theme.status_bar = color("#1f1f1f");
}

#[cfg(test)]
mod tests {
    use gpui_kit::{Hsla, Rgba};

    use super::*;

    #[test]
    fn dark_palette_overrides_every_bedub_role() {
        let mut theme = Theme::from(ThemeColor::dark().as_ref());
        apply(&mut theme);

        // Compare rounded 8-bit RGB: named kit colours convert from HSL, so
        // their floats differ from the same literal hex by rounding.
        fn rgb(color: Hsla) -> [u8; 3] {
            let rgba = Rgba::from(color);
            [rgba.r, rgba.g, rgba.b].map(|channel| (channel * 255.).round() as u8)
        }

        fn assert_color(actual: Hsla, hex: &str) {
            let expected = try_parse_color(hex).unwrap();
            assert_eq!(rgb(actual), rgb(expected), "{hex}");
        }

        assert_eq!(theme.font_size, px(15.));
        assert!(!theme.focus_ring);
        assert_color(theme.background, "#171717");
        assert_color(theme.foreground, "#e5e5e5");
        assert_color(theme.muted_foreground, "#a3a3a3");
        assert_color(theme.border, "#ffffff0d");
        assert_eq!(theme.border.a, 13. / 255.);
        assert_color(theme.muted, "#262626");
        assert_color(theme.accent, "#404040");
        assert_color(theme.secondary, "#1f1f1f");
        assert_color(theme.secondary_active, "#404040");
        assert_color(theme.popover, "#262626");
        assert_color(theme.primary, "#404040");
        assert_color(theme.button_primary, "#404040");
        assert_color(theme.button_primary_hover, "#333333");
        assert_color(theme.button_primary_active, "#333333");
        assert_color(theme.button_primary_foreground, "#e5e5e5");
        assert_color(theme.primary_foreground, "#e5e5e5");
        assert_color(theme.primary_hover, "#333333");
        assert_color(theme.primary_active, "#333333");
        assert_color(theme.ring, "#d4d4d459");
        assert_eq!(theme.ring.a, 89. / 255.);
        assert_color(theme.danger_foreground, "#171717");
        assert_color(theme.caret, "#fafafa");
        assert_color(theme.selection, "#3b82f6");
        assert_eq!(theme.selection.a, 0.5);
        assert_color(theme.sidebar, "#1f1f1f");
        assert_color(theme.title_bar, "#1f1f1f");
        assert_color(theme.status_bar, "#1f1f1f");
    }
}
