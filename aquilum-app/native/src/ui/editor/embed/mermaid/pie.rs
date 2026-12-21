use std::f64::consts::{FRAC_PI_2, TAU};

use masonry::core::BrushIndex;
use masonry::kurbo::{Arc, BezPath, Circle, PathEl, Point, Rect, Shape, Stroke, Vec2};
use masonry::parley::Layout;

use super::centered_layout;
use super::model::clean_label;
use crate::ui::editor::embed::drawing::{Drawing, Item, Paint, Tone};
use crate::ui::editor::embed::{Font, Spec};
use crate::ui::editor::markdown;

const PAD: f64 = 24.0;
const RADIUS: f64 = 88.0;
const LEGEND_GAP: f64 = 32.0;
const SWATCH: f64 = 12.0;

const SLICE_TONES: [Tone; 7] = [
    Tone::Accent,
    Tone::Info,
    Tone::Success,
    Tone::Warning,
    Tone::Idea,
    Tone::Danger,
    Tone::Edge,
];

pub(super) fn render(lines: &[&str], available: f64, make: &mut dyn FnMut(&Spec) -> Layout<BrushIndex>) -> Result<Drawing, String> {
    let mut show_data = false;
    let mut title: Option<String> = None;
    let mut slices: Vec<(String, f64)> = Vec::new();

    for (idx, raw) in lines.iter().enumerate() {
        let line = raw.split("%%").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if idx == 0 {
            let mut rest = line.get(3..).unwrap_or("").trim();
            loop {
                let rest_l = rest.to_ascii_lowercase();
                if rest_l == "showdata" || rest_l.starts_with("showdata ") || rest_l.starts_with("showdata\t") {
                    show_data = true;
                    rest = rest.get(8..).unwrap_or("").trim();
                    continue;
                }
                if rest_l.starts_with("title ") || rest_l.starts_with("title\t") {
                    let t = clean_label(rest.get(5..).unwrap_or(""));
                    if !t.is_empty() {
                        title = Some(t);
                    }
                    break;
                }
                break;
            }
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("title ") {
            title = Some(clean_label(&line[6..]));
            continue;
        }
        if let Some((lbl, val_str)) = line.split_once(':') {
            if let Ok(val) = val_str.trim().parse::<f64>() {
                if val > 0.0 && val.is_finite() {
                    slices.push((clean_label(lbl), val));
                }
            }
        }
    }

    let total: f64 = slices.iter().map(|(_, v)| *v).sum();
    if slices.is_empty() || total <= 0.0 {
        return Err("No valid pie slices found".to_owned());
    }

    let mut legend_rows = Vec::with_capacity(slices.len());
    let mut max_legend_w = 0.0_f64;
    for (label, val) in &slices {
        let pct = (*val / total) * 100.0;
        let row_text = if show_data {
            format!("{label} ({val} · {pct:.1}%)")
        } else {
            format!("{label} ({pct:.1}%)")
        };
        let layout = make(&Spec::plain(&row_text, Font::Ui(12), markdown::TEXT));
        max_legend_w = max_legend_w.max(f64::from(layout.width()));
        legend_rows.push((layout, row_text));
    }

    let title_layout = title.as_deref().map(|t| (centered_layout(t, Font::Ui(14), markdown::TEXT, true, 360.0, make), t.to_owned()));
    let title_h = title_layout.as_ref().map_or(0.0, |(l, _)| f64::from(l.height()) + 16.0);

    let pie_d = RADIUS * 2.0;
    let legend_w = SWATCH + 10.0 + max_legend_w;
    let content_w = (pie_d + LEGEND_GAP + legend_w + PAD * 2.0).max(
        title_layout.as_ref().map_or(0.0, |(l, _)| f64::from(l.width()) + PAD * 2.0),
    );
    let legend_h = legend_rows.len() as f64 * 24.0;
    let body_h = pie_d.max(legend_h);
    let total_h = PAD * 2.0 + title_h + body_h;
    let (scale, card_w, card_h, dx, dy) = super::fit_card(available, content_w, total_h, 120.0);

    let mut items = Vec::new();
    if let Some((layout, text)) = title_layout {
        let tx = (card_w / scale) / 2.0 - f64::from(layout.width()) / 2.0;
        items.push(Item::Text(Point::new(tx, PAD + dy), layout, text));
    }

    let center = Point::new(dx + PAD + RADIUS, dy + PAD + title_h + body_h / 2.0);
    let mut angle = -FRAC_PI_2;
    for (i, (_, val)) in slices.iter().enumerate() {
        let frac = *val / total;
        let sweep = frac * TAU;
        let tone = SLICE_TONES[i % SLICE_TONES.len()];
        let path = if sweep >= TAU - 1e-4 {
            Circle::new(center, RADIUS).to_path(0.1)
        } else {
            let arc = Arc {
                center,
                radii: Vec2::new(RADIUS, RADIUS),
                start_angle: angle,
                sweep_angle: sweep,
                x_rotation: 0.0,
            };
            let mut p = BezPath::new();
            p.move_to(center);
            for el in arc.to_path(0.1).elements() {
                match *el {
                    PathEl::MoveTo(pt) => p.line_to(pt),
                    other => p.push(other),
                }
            }
            p.close_path();
            p
        };
        items.push(Item::Shape {
            path,
            fill: Some(Paint::Tone(tone)),
            stroke: Some((Paint::Tone(Tone::NodeBg), Stroke::new(1.5))),
        });

        if frac >= 0.05 {
            let mid_angle = angle + sweep / 2.0;
            let r_lbl = RADIUS * 0.62;
            let lx = center.x + r_lbl * mid_angle.cos();
            let ly = center.y + r_lbl * mid_angle.sin();
            let pct_txt = format!("{:.0}%", frac * 100.0);
            let pct_layout = make(&Spec {
                bold: true,
                ..Spec::plain(&pct_txt, Font::Ui(11), markdown::ON_ACCENT)
            });
            let pos = Point::new(
                lx - f64::from(pct_layout.width()) / 2.0,
                ly - f64::from(pct_layout.height()) / 2.0,
            );
            items.push(Item::Text(pos, pct_layout, pct_txt));
        }

        angle += sweep;
    }

    let legend_x = dx + PAD + pie_d + LEGEND_GAP;
    let mut ly = dy + PAD + title_h + (body_h - legend_h) / 2.0;
    for (i, (layout, text)) in legend_rows.into_iter().enumerate() {
        let tone = SLICE_TONES[i % SLICE_TONES.len()];
        let swatch_rect = Rect::new(legend_x, ly + 4.0, legend_x + SWATCH, ly + 4.0 + SWATCH);
        items.push(Item::Shape {
            path: swatch_rect.to_rounded_rect(3.0).to_path(0.1),
            fill: Some(Paint::Tone(tone)),
            stroke: None,
        });
        items.push(Item::Text(Point::new(legend_x + SWATCH + 10.0, ly + 2.0), layout, text));
        ly += 24.0;
    }

    let mut drawing = Drawing::card(available.max(1.0), card_h, items);
    drawing.width = card_w;
    drawing.scale = scale;
    Ok(drawing)
}
