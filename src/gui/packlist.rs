use crate::gui::options::{SCROLLBAR_GAP, SCROLLBAR_W};
use crate::gui::painter::Painter;
use crate::gui::tooltip::translate;
use crate::gui::widgets::{HeaderFooter, TextBox};
use crate::text::{GRAY, LINE_HEIGHT, Span, Style};

pub(in crate::gui) const RELOAD: &str = "R";

pub(in crate::gui) const SEARCH_H: f32 = 15.0;
pub(in crate::gui) const TITLE_Y: f32 = 4.0;
pub(in crate::gui) const DROP_INFO_Y: f32 = TITLE_Y + LINE_HEIGHT + 4.0;
pub(in crate::gui) const SEARCH_Y: f32 = DROP_INFO_Y + LINE_HEIGHT + 4.0;
pub(in crate::gui) const LAYOUT: HeaderFooter =
    HeaderFooter::new(SEARCH_Y + SEARCH_H + 4.0, HeaderFooter::DEFAULT_H);
pub(in crate::gui) const SEARCH_MAX_LEN: usize = 32;

pub(in crate::gui) const LIST_W: f32 = 200.0;
pub(in crate::gui) const LIST_GAP: f32 = 15.0;
pub(in crate::gui) const ROW_H: f32 = 36.0;
pub(in crate::gui) const HEADER_H: f32 = 13.0;
pub(in crate::gui) const ROW_W: f32 = LIST_W - 4.0;
pub(in crate::gui) const PADDING: f32 = 2.0;
pub(in crate::gui) const ICON: f32 = 32.0;
pub(in crate::gui) const TEXT_W: f32 = 157.0;
pub(in crate::gui) const BAR_ROW_W: f32 = LIST_W - SCROLLBAR_W - SCROLLBAR_GAP;
pub(in crate::gui) const HOVER_FILL: u32 = 0xA090_9090;

pub(in crate::gui) struct Search {
    needle: String,
    blank: bool,
}

impl Search {
    pub(in crate::gui) fn of(search: &TextBox) -> Search {
        let needle = search.text.to_lowercase();
        Search {
            blank: needle.trim().is_empty(),
            needle,
        }
    }

    pub(in crate::gui) fn matches(&self, haystack: &str) -> bool {
        self.blank || haystack.contains(&self.needle)
    }
}

pub(in crate::gui) enum Action {
    Select(usize),
    Unselect(usize),
    Up(usize),
    Down(usize),
}

pub(in crate::gui) fn tint_default(spans: &mut [Span], color: u32) {
    for span in spans {
        if span.style.color == Style::default().color {
            span.style.color = color;
        }
    }
}

pub(in crate::gui) fn decorate(mut description: Vec<Span>, source: &str) -> Vec<Span> {
    tint_default(&mut description, GRAY);
    description.push(Span::colored(
        format!(" ({})", translate(source, &[])),
        GRAY,
    ));
    description
}

pub(in crate::gui) fn header(p: &mut Painter, title: &str, left: f32, top: f32, list_w: f32) {
    let spans = [Span {
        text: title.to_owned(),
        style: Style {
            bold: true,
            underline: true,
            ..Style::colored(0xFF_FFFF)
        },
    }];
    let w = p.atlas.font.width(&spans);
    p.text(
        &spans,
        (left + (list_w - w) / 2.0).floor(),
        top + (HEADER_H - LINE_HEIGHT) / 2.0 + 1.0,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
pub(in crate::gui) fn entry_text(
    p: &mut Painter,
    name: &str,
    description: &[Span],
    cx: f32,
    cy: f32,
    name_w: f32,
    description_w: f32,
) {
    let x = cx + ICON + PADDING;
    let name = p
        .atlas
        .font
        .trim_to_width(&[Span::colored(name, 0xFF_FFFF)], name_w);
    p.text(&name, x, cy + 1.0, true);
    let lines = p.atlas.font.wrap(description, description_w);
    for (i, line) in lines.iter().take(2).enumerate() {
        p.text(line, x, cy + 12.0 + i as f32 * LINE_HEIGHT, true);
    }
}

pub(in crate::gui) fn control(p: &mut Painter, name: &str, highlighted: bool, x: f32, y: f32) {
    let sprite = if highlighted {
        format!("transferable_list/{name}_highlighted")
    } else {
        format!("transferable_list/{name}")
    };
    p.sprite(&sprite, x, y, ICON, ICON);
}
