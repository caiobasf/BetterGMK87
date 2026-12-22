//! Icons a profile can have, drawn by hand like the ones of the menu.

use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Shape, Stroke, StrokeKind};
use serde::{Deserialize, Serialize};

use crate::theme;

/// Files keep the names, so they must not change. An unknown one (from a newer app) is the default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileIcon {
    Home,
    Star,
    Heart,
    Bolt,
    Moon,
    Gamepad,
    Crosshair,
    Sword,
    Shield,
    Trophy,
    Flag,
    Ghost,
    Dice,
    Headset,
    Briefcase,
    Code,
    Chart,
    Document,
    Chat,
    Book,
    Camera,
    Clapper,
    Scissors,
    Play,
    Microphone,
    Music,
    Pen,
    Palette,
    Picture,
    Cube,
    /// Last because serde wants the catch-all there.
    #[default]
    #[serde(other)]
    Person,
}

use ProfileIcon as I;

/// The groups of the picker; the names are keys of the i18n tables.
pub const GROUPS: [(&str, &[ProfileIcon]); 5] = [
    ("General", &[I::Person, I::Home, I::Star, I::Heart, I::Bolt, I::Moon]),
    (
        "Games",
        &[
            I::Gamepad,
            I::Crosshair,
            I::Sword,
            I::Shield,
            I::Trophy,
            I::Flag,
            I::Ghost,
            I::Dice,
            I::Headset,
        ],
    ),
    (
        "Work and study",
        &[I::Briefcase, I::Code, I::Chart, I::Document, I::Chat, I::Book],
    ),
    (
        "Video and audio",
        &[
            I::Camera,
            I::Clapper,
            I::Scissors,
            I::Play,
            I::Microphone,
            I::Music,
        ],
    ),
    ("Design", &[I::Pen, I::Palette, I::Picture, I::Cube]),
];

/// From -1 to 1, y down.
type P = (f32, f32);

enum Op {
    Line(&'static [P]),
    Loop(&'static [P]),
    /// Convex only.
    Fill(&'static [P]),
    Ring(P, f32),
    Dot(P, f32),
    /// Corners and rounding.
    Box(P, P, f32),
    /// Center, radius and the angles in degrees, clockwise from the right.
    Arc(P, f32, f32, f32),
}

use Op::{Arc, Box, Dot, Fill, Line, Loop, Ring};

impl ProfileIcon {
    pub fn label(self) -> &'static str {
        match self {
            I::Person => "Person",
            I::Home => "Home",
            I::Star => "Star",
            I::Heart => "Heart",
            I::Bolt => "Lightning",
            I::Moon => "Moon",
            I::Gamepad => "Gamepad",
            I::Crosshair => "Crosshair",
            I::Sword => "Sword",
            I::Shield => "Shield",
            I::Trophy => "Trophy",
            I::Flag => "Flag",
            I::Ghost => "Ghost",
            I::Dice => "Dice",
            I::Headset => "Headset",
            I::Briefcase => "Briefcase",
            I::Code => "Programming",
            I::Chart => "Chart",
            I::Document => "Document",
            I::Chat => "Chat",
            I::Book => "Book",
            I::Camera => "Video camera",
            I::Clapper => "Clapperboard",
            I::Scissors => "Scissors",
            I::Play => "Play button",
            I::Microphone => "Microphone",
            I::Music => "Music",
            I::Pen => "Pen",
            I::Palette => "Color palette",
            I::Picture => "Picture",
            I::Cube => "3D cube",
        }
    }

    fn ops(self) -> &'static [Op] {
        match self {
            I::Person => &[Ring((0.0, -0.4), 0.42), Arc((0.0, 0.92), 0.78, 180.0, 360.0)],
            I::Home => &[
                Line(&[(-0.95, 0.0), (0.0, -0.85), (0.95, 0.0)]),
                Line(&[(-0.65, -0.2), (-0.65, 0.85), (0.65, 0.85), (0.65, -0.2)]),
                Line(&[(-0.2, 0.85), (-0.2, 0.25), (0.2, 0.25), (0.2, 0.85)]),
            ],
            I::Star => &[Loop(&[
                (0.0, -0.95),
                (0.27, -0.33),
                (0.92, -0.27),
                (0.43, 0.17),
                (0.57, 0.82),
                (0.0, 0.48),
                (-0.57, 0.82),
                (-0.43, 0.17),
                (-0.92, -0.27),
                (-0.27, -0.33),
            ])],
            I::Heart => &[
                Arc((-0.44, -0.28), 0.46, 150.0, 360.0),
                Arc((0.46, -0.28), 0.46, 180.0, 390.0),
                Line(&[(-0.84, -0.05), (0.0, 0.85), (0.86, -0.05)]),
            ],
            I::Bolt => &[Loop(&[
                (0.2, -0.95),
                (-0.6, 0.15),
                (-0.05, 0.15),
                (-0.2, 0.95),
                (0.6, -0.2),
                (0.05, -0.2),
            ])],
            I::Moon => &[
                Arc((0.0, 0.0), 0.85, 5.0, 265.0),
                Arc((0.42, -0.42), 0.62, 55.0, 215.0),
            ],
            I::Gamepad => &[
                Line(&[
                    (-0.45, -0.5),
                    (0.45, -0.5),
                    (0.75, -0.35),
                    (0.97, 0.4),
                    (0.85, 0.68),
                    (0.6, 0.65),
                    (0.3, 0.25),
                    (-0.3, 0.25),
                    (-0.6, 0.65),
                    (-0.85, 0.68),
                    (-0.97, 0.4),
                    (-0.75, -0.35),
                    (-0.45, -0.5),
                ]),
                Line(&[(-0.62, -0.12), (-0.22, -0.12)]),
                Line(&[(-0.42, -0.32), (-0.42, 0.08)]),
                Dot((0.32, -0.02), 0.1),
                Dot((0.56, -0.22), 0.1),
            ],
            I::Crosshair => &[
                Ring((0.0, 0.0), 0.62),
                Line(&[(0.0, -0.95), (0.0, -0.35)]),
                Line(&[(0.0, 0.35), (0.0, 0.95)]),
                Line(&[(-0.95, 0.0), (-0.35, 0.0)]),
                Line(&[(0.35, 0.0), (0.95, 0.0)]),
                Dot((0.0, 0.0), 0.1),
            ],
            I::Sword => &[
                Loop(&[(0.9, -0.9), (0.85, -0.5), (-0.2, 0.5), (-0.5, 0.2), (0.5, -0.85)]),
                Line(&[(-0.75, 0.05), (-0.05, 0.75)]),
                Line(&[(-0.4, 0.4), (-0.85, 0.85)]),
            ],
            I::Shield => &[
                Loop(&[
                    (0.0, -0.92),
                    (0.75, -0.62),
                    (0.72, 0.1),
                    (0.45, 0.6),
                    (0.0, 0.93),
                    (-0.45, 0.6),
                    (-0.72, 0.1),
                    (-0.75, -0.62),
                ]),
                Line(&[(-0.3, 0.0), (-0.05, 0.28), (0.36, -0.25)]),
            ],
            I::Trophy => &[
                Line(&[(-0.5, -0.85), (0.5, -0.85)]),
                Line(&[(-0.5, -0.85), (-0.48, -0.2), (-0.2, 0.2), (0.2, 0.2), (0.48, -0.2), (0.5, -0.85)]),
                Arc((-0.55, -0.45), 0.32, 80.0, 280.0),
                Arc((0.55, -0.45), 0.32, -100.0, 100.0),
                Line(&[(0.0, 0.2), (0.0, 0.75)]),
                Line(&[(-0.45, 0.85), (0.45, 0.85)]),
            ],
            I::Flag => &[
                Line(&[(-0.7, -0.9), (-0.7, 0.95)]),
                Loop(&[(-0.7, -0.8), (0.85, -0.8), (0.85, 0.2), (-0.7, 0.2)]),
                Fill(&[(-0.7, -0.8), (-0.18, -0.8), (-0.18, -0.3), (-0.7, -0.3)]),
                Fill(&[(0.34, -0.8), (0.85, -0.8), (0.85, -0.3), (0.34, -0.3)]),
                Fill(&[(-0.18, -0.3), (0.34, -0.3), (0.34, 0.2), (-0.18, 0.2)]),
            ],
            I::Ghost => &[
                Arc((0.0, -0.2), 0.7, 180.0, 360.0),
                Line(&[
                    (-0.7, -0.2),
                    (-0.7, 0.85),
                    (-0.35, 0.55),
                    (0.0, 0.85),
                    (0.35, 0.55),
                    (0.7, 0.85),
                    (0.7, -0.2),
                ]),
                Dot((-0.25, -0.2), 0.13),
                Dot((0.25, -0.2), 0.13),
            ],
            I::Dice => &[
                Box((-0.8, -0.8), (0.8, 0.8), 0.28),
                Dot((-0.36, -0.36), 0.13),
                Dot((0.36, -0.36), 0.13),
                Dot((0.0, 0.0), 0.13),
                Dot((-0.36, 0.36), 0.13),
                Dot((0.36, 0.36), 0.13),
            ],
            I::Headset => &[
                Arc((0.0, 0.0), 0.78, 180.0, 360.0),
                Box((-0.95, 0.0), (-0.55, 0.62), 0.15),
                Box((0.55, 0.0), (0.95, 0.62), 0.15),
                Line(&[(0.75, 0.62), (0.55, 0.88), (0.1, 0.88)]),
            ],
            I::Briefcase => &[
                Box((-0.9, -0.4), (0.9, 0.78), 0.18),
                Line(&[(-0.35, -0.4), (-0.35, -0.78), (0.35, -0.78), (0.35, -0.4)]),
                Line(&[(-0.9, 0.12), (0.9, 0.12)]),
                Dot((0.0, 0.12), 0.13),
            ],
            I::Code => &[
                Line(&[(-0.5, -0.5), (-0.95, 0.0), (-0.5, 0.5)]),
                Line(&[(0.5, -0.5), (0.95, 0.0), (0.5, 0.5)]),
                Line(&[(0.2, -0.75), (-0.2, 0.75)]),
            ],
            I::Chart => &[
                Line(&[(-0.85, -0.85), (-0.85, 0.85), (0.9, 0.85)]),
                Line(&[(-0.5, 0.35), (-0.1, -0.15), (0.2, 0.12), (0.8, -0.6)]),
                Line(&[(0.42, -0.62), (0.82, -0.62), (0.82, -0.22)]),
            ],
            I::Document => &[
                Loop(&[(-0.65, -0.9), (0.25, -0.9), (0.68, -0.45), (0.68, 0.9), (-0.65, 0.9)]),
                Line(&[(-0.32, -0.1), (0.35, -0.1)]),
                Line(&[(-0.32, 0.2), (0.35, 0.2)]),
                Line(&[(-0.32, 0.5), (0.1, 0.5)]),
            ],
            I::Chat => &[
                Loop(&[
                    (-0.9, -0.72),
                    (0.9, -0.72),
                    (0.9, 0.42),
                    (-0.15, 0.42),
                    (-0.55, 0.85),
                    (-0.55, 0.42),
                    (-0.9, 0.42),
                ]),
                Dot((-0.42, -0.14), 0.11),
                Dot((0.0, -0.14), 0.11),
                Dot((0.42, -0.14), 0.11),
            ],
            I::Book => &[
                Line(&[(0.0, -0.55), (0.0, 0.78)]),
                Loop(&[
                    (0.0, -0.55),
                    (-0.4, -0.75),
                    (-0.92, -0.75),
                    (-0.92, 0.55),
                    (-0.4, 0.55),
                    (0.0, 0.78),
                    (0.4, 0.55),
                    (0.92, 0.55),
                    (0.92, -0.75),
                    (0.4, -0.75),
                ]),
            ],
            I::Camera => &[
                Box((-0.95, -0.5), (0.4, 0.55), 0.2),
                Loop(&[(0.4, -0.05), (0.95, -0.42), (0.95, 0.47), (0.4, 0.1)]),
            ],
            I::Clapper => &[
                Box((-0.85, -0.2), (0.85, 0.82), 0.1),
                Loop(&[(-0.85, -0.25), (-0.95, -0.6), (0.7, -0.98), (0.8, -0.62)]),
                Line(&[(-0.42, -0.72), (-0.22, -0.4)]),
                Line(&[(0.12, -0.85), (0.32, -0.52)]),
            ],
            I::Scissors => &[
                Ring((-0.55, 0.62), 0.28),
                Ring((0.55, 0.62), 0.28),
                Line(&[(-0.4, 0.38), (0.45, -0.92)]),
                Line(&[(0.4, 0.38), (-0.45, -0.92)]),
            ],
            I::Play => &[
                Ring((0.0, 0.0), 0.88),
                Fill(&[(-0.26, -0.44), (0.48, 0.0), (-0.26, 0.44)]),
            ],
            I::Microphone => &[
                Box((-0.32, -0.95), (0.32, 0.2), 0.32),
                Arc((0.0, -0.1), 0.62, 0.0, 180.0),
                Line(&[(0.0, 0.52), (0.0, 0.88)]),
                Line(&[(-0.35, 0.9), (0.35, 0.9)]),
            ],
            I::Music => &[
                Dot((-0.52, 0.62), 0.28),
                Dot((0.52, 0.42), 0.28),
                Line(&[(-0.28, 0.6), (-0.28, -0.62), (0.76, -0.85), (0.76, 0.4)]),
                Line(&[(-0.28, -0.32), (0.76, -0.55)]),
            ],
            I::Pen => &[
                Loop(&[(-0.9, 0.9), (-0.72, 0.28), (0.45, -0.88), (0.88, -0.45), (-0.28, 0.72)]),
                Line(&[(0.18, -0.6), (0.6, -0.18)]),
            ],
            I::Palette => &[
                Arc((0.0, 0.0), 0.88, 75.0, 375.0),
                Line(&[(0.23, 0.85), (0.1, 0.5), (0.35, 0.3), (0.85, 0.23)]),
                Dot((-0.42, 0.22), 0.13),
                Dot((-0.35, -0.32), 0.13),
                Dot((0.15, -0.5), 0.13),
                Dot((0.5, -0.12), 0.13),
            ],
            I::Picture => &[
                Box((-0.9, -0.72), (0.9, 0.72), 0.16),
                Dot((-0.42, -0.26), 0.15),
                Line(&[(-0.88, 0.45), (-0.25, -0.02), (0.12, 0.3), (0.42, 0.05), (0.88, 0.42)]),
            ],
            I::Cube => &[
                Loop(&[
                    (0.0, -0.95),
                    (0.82, -0.48),
                    (0.82, 0.48),
                    (0.0, 0.95),
                    (-0.82, 0.48),
                    (-0.82, -0.48),
                ]),
                Line(&[(-0.82, -0.48), (0.0, 0.0), (0.82, -0.48)]),
                Line(&[(0.0, 0.0), (0.0, 0.95)]),
            ],
        }
    }
}

pub fn paint(p: &egui::Painter, rect: Rect, icon: ProfileIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) / 2.0;
    let at = |(x, y): P| c + vec2(x, y) * r;
    let all = |v: &[P]| v.iter().map(|&q| at(q)).collect::<Vec<Pos2>>();
    let s = Stroke::new((r * 0.15).max(1.3), color);
    for op in icon.ops() {
        match *op {
            Line(v) => p.add(Shape::line(all(v), s)),
            Loop(v) => p.add(Shape::closed_line(all(v), s)),
            Fill(v) => p.add(Shape::convex_polygon(all(v), color, Stroke::NONE)),
            Ring(o, k) => p.circle_stroke(at(o), k * r, s),
            Dot(o, k) => p.circle_filled(at(o), k * r, color),
            Box(a, b, k) => p.rect_stroke(
                Rect::from_min_max(at(a), at(b)),
                k * r,
                s,
                StrokeKind::Middle,
            ),
            Arc(o, k, from, to) => {
                let steps = ((to - from).abs() / 12.0).ceil().max(2.0);
                let points = (0..=steps as usize)
                    .map(|i| {
                        let a = (from + (to - from) * i as f32 / steps).to_radians();
                        at(o) + vec2(a.cos(), a.sin()) * k * r
                    })
                    .collect();
                p.add(Shape::line(points, s))
            }
        };
    }
}

/// The icon on a round badge in the accent color, or quiet when `strong` is off.
pub fn badge(p: &egui::Painter, center: Pos2, size: f32, icon: ProfileIcon, strong: bool) {
    let (fill, ink) = if strong {
        (theme::accent(), theme::on_accent())
    } else {
        (theme::raised(), theme::text())
    };
    p.circle_filled(center, size / 2.0, fill);
    paint(
        p,
        Rect::from_center_size(center, vec2(size, size) * 0.52),
        icon,
        ink,
    );
}

/// All the icons, by group. Returns whether another one was picked.
pub fn picker(ui: &mut egui::Ui, chosen: &mut ProfileIcon) -> bool {
    let before = *chosen;
    for (name, icons) in GROUPS {
        theme::eyebrow(ui, crate::i18n::t(name));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for &icon in icons {
                let on = *chosen == icon;
                let (rect, response) =
                    ui.allocate_exact_size(vec2(40.0, 40.0), egui::Sense::click());
                let p = ui.painter();
                let fill = match (on, response.hovered()) {
                    (true, _) => theme::accent(),
                    (_, true) => theme::hover(),
                    _ => theme::panel(),
                };
                p.rect_filled(rect, 10.0, fill);
                if response.has_focus() {
                    let ring = Stroke::new(1.5, theme::muted());
                    p.rect_stroke(rect, 10.0, ring, StrokeKind::Outside);
                }
                let ink = if on {
                    theme::on_accent()
                } else {
                    theme::text()
                };
                let mark = Rect::from_center_size(
                    pos2(rect.center().x, rect.center().y),
                    vec2(21.0, 21.0),
                );
                paint(p, mark, icon, ink);
                let label = crate::i18n::t(icon.label());
                response.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label)
                });
                if response
                    .on_hover_text(label)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *chosen = icon;
                }
            }
        });
        ui.add_space(6.0);
    }
    *chosen != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_in_one_group_translated_and_inside_its_square() {
        let mut seen = Vec::new();
        for (group, icons) in GROUPS {
            assert!(crate::i18n::in_all(group).iter().all(|s| !s.is_empty()));
            for &icon in icons {
                assert!(!seen.contains(&icon), "{icon:?} twice");
                seen.push(icon);
                let [en, pt, _] = crate::i18n::in_all(icon.label());
                assert!(!en.is_empty() && !pt.is_empty());
                for op in icon.ops() {
                    if let Line(v) | Loop(v) | Fill(v) = op {
                        assert!(v.iter().all(|q| q.0.abs() <= 1.0 && q.1.abs() <= 1.0));
                    }
                }
            }
        }
        assert_eq!(seen.len(), 31);
    }

    #[test]
    fn files_keep_the_icon_and_survive_an_unknown_one() {
        let json = serde_json::to_string(&ProfileIcon::Gamepad).unwrap();
        assert_eq!(json, "\"gamepad\"");
        let back: ProfileIcon = serde_json::from_str(&json).unwrap();
        assert_eq!(back, ProfileIcon::Gamepad);
        let new: ProfileIcon = serde_json::from_str("\"spaceship\"").unwrap();
        assert_eq!(new, ProfileIcon::Person);
    }
}
