//! Hand-drawn F-key rail icons (slice 24). Plain egui painter
//! line shapes owned by this app — no emoji, no bitmap or Decor
//! artwork. Icons are drawn inside a square rect so the rail can
//! scale them with the button height.

use eframe::egui::{Color32, Painter, Rect, Stroke, StrokeKind, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FKeyIcon {
    Help,
    Search,
    Misc,
    Complete,
    Save,
    Void,
    Packing,
    Print,
    Map,
    Deposit,
    Email,
}

pub(crate) fn draw(painter: &Painter, rect: Rect, icon: FKeyIcon, color: Color32) {
    let stroke = Stroke::new(1.7, color);
    let p = |x: f32, y: f32| rect.min + Vec2::new(rect.width() * x, rect.height() * y);
    let w = rect.width();
    let square = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(p(x0, y0), p(x1, y1));
    match icon {
        FKeyIcon::Help => {
            painter.line(
                vec![
                    p(0.30, 0.34),
                    p(0.34, 0.20),
                    p(0.50, 0.12),
                    p(0.67, 0.20),
                    p(0.70, 0.35),
                    p(0.50, 0.52),
                    p(0.50, 0.63),
                ],
                stroke,
            );
            painter.circle_filled(p(0.50, 0.84), w * 0.055, color);
        }
        FKeyIcon::Search => {
            painter.circle_stroke(p(0.42, 0.42), w * 0.24, stroke);
            painter.line_segment([p(0.60, 0.60), p(0.84, 0.84)], Stroke::new(2.0, color));
        }
        FKeyIcon::Misc => {
            painter.line_segment([p(0.50, 0.16), p(0.50, 0.84)], stroke);
            painter.line_segment([p(0.20, 0.33), p(0.80, 0.67)], stroke);
            painter.line_segment([p(0.80, 0.33), p(0.20, 0.67)], stroke);
        }
        FKeyIcon::Complete => {
            painter.line(
                vec![p(0.15, 0.52), p(0.40, 0.77), p(0.85, 0.24)],
                Stroke::new(2.0, color),
            );
        }
        FKeyIcon::Save => {
            // Floppy-ish: body, shutter, label.
            painter.rect_stroke(
                square(0.15, 0.15, 0.85, 0.85),
                1.5,
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                square(0.32, 0.15, 0.68, 0.38),
                1.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([p(0.41, 0.25), p(0.59, 0.25)], stroke);
            painter.rect_stroke(
                square(0.26, 0.52, 0.74, 0.85),
                1.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([p(0.35, 0.65), p(0.65, 0.65)], stroke);
            painter.line_segment([p(0.35, 0.75), p(0.57, 0.75)], stroke);
        }
        FKeyIcon::Void => {
            painter.line_segment([p(0.18, 0.18), p(0.82, 0.82)], Stroke::new(1.9, color));
            painter.line_segment([p(0.82, 0.18), p(0.18, 0.82)], Stroke::new(1.9, color));
        }
        FKeyIcon::Packing => {
            // Box: front face + top/side lid edges.
            painter.rect_stroke(
                square(0.16, 0.40, 0.66, 0.84),
                1.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line(
                vec![
                    p(0.16, 0.40),
                    p(0.34, 0.22),
                    p(0.84, 0.22),
                    p(0.84, 0.66),
                    p(0.66, 0.84),
                ],
                stroke,
            );
            painter.line_segment([p(0.66, 0.40), p(0.84, 0.22)], stroke);
            painter.line_segment([p(0.34, 0.22), p(0.34, 0.48)], stroke);
        }
        FKeyIcon::Print => {
            // Feed paper, printer body, output sheet.
            painter.rect_stroke(
                square(0.30, 0.14, 0.70, 0.38),
                1.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                square(0.14, 0.38, 0.86, 0.66),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.rect_stroke(
                square(0.28, 0.56, 0.72, 0.86),
                1.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line_segment([p(0.36, 0.69), p(0.64, 0.69)], stroke);
            painter.line_segment([p(0.36, 0.78), p(0.58, 0.78)], stroke);
            painter.circle_filled(p(0.74, 0.47), w * 0.035, color);
        }
        FKeyIcon::Map => {
            // Map pin: ring head + point + centre dot.
            painter.circle_stroke(p(0.50, 0.38), w * 0.20, stroke);
            painter.line(vec![p(0.34, 0.54), p(0.50, 0.86), p(0.66, 0.54)], stroke);
            painter.circle_filled(p(0.50, 0.38), w * 0.06, color);
        }
        FKeyIcon::Deposit => {
            // Banknote with a centre coin.
            painter.rect_stroke(
                square(0.10, 0.30, 0.90, 0.70),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.circle_stroke(p(0.50, 0.50), w * 0.14, stroke);
            painter.circle_filled(p(0.24, 0.50), w * 0.035, color);
            painter.circle_filled(p(0.76, 0.50), w * 0.035, color);
        }
        FKeyIcon::Email => {
            painter.rect_stroke(
                square(0.12, 0.26, 0.88, 0.74),
                2.0,
                stroke,
                StrokeKind::Inside,
            );
            painter.line(vec![p(0.12, 0.26), p(0.50, 0.56), p(0.88, 0.26)], stroke);
        }
    }
}
