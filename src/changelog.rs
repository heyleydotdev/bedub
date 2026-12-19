//! Parses and renders the bundled Changelog and GitHub release notes.

use std::sync::OnceLock;

use gpui_kit::{
    component::{label::Label, ActiveTheme as _},
    prelude::*,
    *,
};

use crate::app::{BODY_WEIGHT, HEADING_WEIGHT};

/// The Changelog shipped with this build.
pub const BUNDLED: &str = include_str!("../CHANGELOG.md");

/// One block of the small Markdown subset Bedub writes: headings, paragraphs and bullets.
/// Inline markup is shown as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading { level: u8, text: String },
    Paragraph(String),
    Bullets(Vec<String>),
}

/// The bundled Changelog without its document title, which the page header already names.
pub fn bundled() -> &'static [Block] {
    static BLOCKS: OnceLock<Vec<Block>> = OnceLock::new();
    BLOCKS.get_or_init(|| {
        let mut blocks = parse(BUNDLED);
        if matches!(blocks.first(), Some(Block::Heading { level: 1, .. })) {
            blocks.remove(0);
        }
        blocks
    })
}

/// Parses headings, paragraphs and bullet lists into blocks in source order.
pub fn parse(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph = Vec::new();
    let mut bullets = Vec::new();

    fn flush(blocks: &mut Vec<Block>, paragraph: &mut Vec<String>, bullets: &mut Vec<String>) {
        if !bullets.is_empty() {
            blocks.push(Block::Bullets(std::mem::take(bullets)));
        }
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(paragraph.join(" ")));
            paragraph.clear();
        }
    }

    for raw in markdown.lines() {
        let line = raw.trim();
        if line.is_empty() {
            flush(&mut blocks, &mut paragraph, &mut bullets);
            continue;
        }
        if let Some((level, text)) = heading(line) {
            flush(&mut blocks, &mut paragraph, &mut bullets);
            blocks.push(Block::Heading {
                level,
                text: text.to_owned(),
            });
        } else if let Some(text) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            if !paragraph.is_empty() {
                blocks.push(Block::Paragraph(paragraph.join(" ")));
                paragraph.clear();
            }
            bullets.push(text.trim().to_owned());
        } else if let Some(last) = bullets.last_mut() {
            last.push(' ');
            last.push_str(line);
        } else {
            paragraph.push(line.to_owned());
        }
    }
    flush(&mut blocks, &mut paragraph, &mut bullets);
    blocks
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let text = line[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, text.trim()))
}

/// Renders parsed blocks as a vertical column for the Changelog page and update dialog.
pub fn render_blocks(blocks: &[Block], cx: &App) -> AnyElement {
    let mut column = div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .font_weight(BODY_WEIGHT);

    for block in blocks {
        column =
            match block {
                Block::Heading { level, text } if *level <= 2 => column.child(
                    Label::new(text.clone())
                        .text_base()
                        .font_weight(HEADING_WEIGHT)
                        .pt_2(),
                ),
                Block::Heading { text, .. } => column.child(
                    Label::new(text.clone())
                        .text_sm()
                        .font_weight(HEADING_WEIGHT)
                        .text_color(cx.theme().muted_foreground),
                ),
                Block::Paragraph(text) => column.child(
                    Label::new(text.clone())
                        .text_sm()
                        .text_color(cx.theme().foreground),
                ),
                Block::Bullets(items) => {
                    column.child(div().flex().flex_col().gap_1().w_full().children(
                        items.iter().map(|item| {
                            div()
                                .flex()
                                .items_start()
                                .gap_2()
                                .w_full()
                                .child(
                                    Label::new("\u{2022}")
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground),
                                )
                                .child(
                                    div().flex_1().min_w(px(0.)).child(
                                        Label::new(item.clone())
                                            .text_sm()
                                            .text_color(cx.theme().foreground),
                                    ),
                                )
                        }),
                    ))
                }
            };
    }

    column.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{bundled, parse, Block};

    #[test]
    fn parses_headings_paragraphs_and_bullets() {
        let blocks = parse(
            "# Title\n\n## 0.2.0 - 2026-12-20\n\n### Added\n\n- First item\n- Second item\n  wraps\n\nA note.\n",
        );
        assert_eq!(
            blocks,
            [
                Block::Heading {
                    level: 1,
                    text: "Title".into()
                },
                Block::Heading {
                    level: 2,
                    text: "0.2.0 - 2026-12-20".into()
                },
                Block::Heading {
                    level: 3,
                    text: "Added".into()
                },
                Block::Bullets(vec!["First item".into(), "Second item wraps".into()]),
                Block::Paragraph("A note.".into()),
            ]
        );
    }

    #[test]
    fn bundled_changelog_omits_its_page_title_and_lists_this_version() {
        assert!(
            !matches!(bundled().first(), Some(Block::Heading { level: 1, .. })),
            "the page header names the Changelog instead"
        );
        assert!(
            bundled().iter().any(|block| matches!(
                block,
                Block::Heading { level: 2, text } if text.starts_with("0.1.0 ")
            )),
            "the bundled Changelog names the first release"
        );
    }
}
