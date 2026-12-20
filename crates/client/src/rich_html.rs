use render::DrawList;
use ui::html::{Parsed, RunStyle, StyleSheet};
use ui::layout::Node;
use ui::rich::{LineMetrics, Measure, RichLayout};

use crate::content::UiContent;
use crate::engine::text::{Antialias, FontFace, Style, TextCache};

pub const GUTTER: f64 = 2.0;
const TAB: &str = "\t";

pub struct Fonts<'a> {
    pub cache: &'a mut TextCache,
    pub antialias: Antialias,
    pub kerning: bool,
}

impl Fonts<'_> {
    pub fn style(&self, run: &RunStyle) -> Style {
        Style {
            antialias: self.antialias,
            kerning: self.kerning,
            ..Style::new(FontFace::of(&run.font_family, run.bold, run.italic), run.font_size.round() as u16, run.color)
        }
    }
}

impl Measure for Fonts<'_> {
    fn width(&mut self, style: &RunStyle, text: &str) -> f64 {
        let style = self.style(style);
        self.cache.width(style, text) as f64
    }

    fn metrics(&mut self, style: &RunStyle) -> LineMetrics {
        let leading = style.leading;
        let style = self.style(style);
        match self.cache.metrics(&style) {
            Some(m) => LineMetrics {
                ascent: m.ascent,
                descent: m.descent,
                line_gap: 0.0,
                line_height: m.ascent + m.descent + leading,
                baseline: m.baseline,
            },
            None => {
                let height = self.cache.line_height(style) as f64;
                LineMetrics { ascent: height, descent: 0.0, line_gap: 0.0, line_height: height + leading, baseline: height }
            }
        }
    }
}

pub fn base_style(ui: &UiContent, node: &Node) -> (RunStyle, Antialias, bool) {
    let spec = ui::paint::text_spec(node, &ui.theme.text);
    let r = spec.rendering;
    let antialias = match r.antialias {
        ui::text::AntiAlias::Normal => Antialias::Normal,
        ui::text::AntiAlias::Advanced => Antialias::Advanced { sharpness: r.sharpness, thickness: r.thickness },
    };
    let style = RunStyle {
        bold: spec.bold,
        italic: spec.italic,
        underline: spec.underline,
        color: spec.color,
        href: None,
        css_class: None,
        font_family: spec.face.to_string(),
        font_size: spec.size as f64,
        leading: node.var("leading").and_then(|v| v.parse().ok()).unwrap_or(0.0),
    };
    (style, antialias, spec.kerning)
}

pub fn link_style() -> StyleSheet {
    let mut sheet = StyleSheet::default();
    sheet.set("a:link", vec![("textDecoration".into(), "underline".into()), ("color".into(), "#006de0".into())]);
    sheet
}

pub struct RichText {
    layout: RichLayout,
    antialias: Antialias,
    kerning: bool,
}

impl RichText {
    pub fn new(ui: &UiContent, cache: &mut TextCache, node: &Node, html: &str, sheet: Option<&StyleSheet>, width: Option<f64>) -> Self {
        let parsed: Parsed = ui::html::parse(html, sheet);
        let (base, antialias, kerning) = base_style(ui, node);
        let runs = ui::html::resolve(&parsed, &base, sheet);
        let mut fonts = Fonts { cache, antialias, kerning };
        let width = width.map(|w| (w - 2.0 * GUTTER).max(1.0));
        let layout = ui::rich::layout(&runs, &base, width, &mut fonts);
        Self { layout, antialias, kerning }
    }

    pub fn lines(&self) -> usize {
        self.layout.lines.len()
    }

    pub fn height(&self) -> i32 {
        (self.layout.text_height + 2.0 * GUTTER).ceil() as i32
    }

    pub fn draw(&self, cache: &mut TextCache, out: &mut DrawList, x: i32, y: i32) {
        let fonts = Fonts { cache, antialias: self.antialias, kerning: self.kerning };
        for line in &self.layout.lines {
            let baseline = y as f64 + GUTTER + line.y + line.metrics.baseline;
            for fragment in line.fragments.iter().filter(|f| f.text != TAB) {
                let style = fonts.style(&fragment.style);
                let fx = (x as f64 + GUTTER + fragment.x).round() as f32;
                let top = baseline as f32 - fonts.cache.ascent(style);
                fonts.cache.draw(out, style, fx, top, &fragment.text);
                if fragment.style.underline && !fragment.text.trim().is_empty() {
                    fonts.cache.underline(out, style, fx, top, fragment.width as f32);
                }
            }
        }
    }

    pub fn link_at(&self, x: i32, y: i32) -> Option<&str> {
        let (local_x, local_y) = (x as f64 - GUTTER, y as f64 - GUTTER);
        let line = self.layout.lines.iter().find(|l| local_y >= l.y && local_y < l.y + l.height)?;
        let fragment = line.fragments.iter().find(|f| local_x >= f.x && local_x < f.x + f.width)?;
        fragment.style.href.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_underlined_in_the_reference_colour() {
        let sheet = link_style();
        assert_eq!(sheet.property("a:link", "color"), Some("#006de0"));
        assert_eq!(sheet.property("a:link", "textDecoration"), Some("underline"));
    }
}
