//! "Changelog" tab of the settings: a timeline of what changed in the app, with moving pictures,
//! search and filters.

use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Sense, Stroke, StrokeKind};
use gmk87_proto::lighting::LEDS;

use crate::app::GmkApp;
use crate::i18n::t;
use crate::{board, keycodes, theme, tr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Channel {
    Stable,
    /// Not in a published version yet; unused right after a release.
    #[allow(dead_code)]
    Beta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tag {
    Feature,
    Improvement,
    Other,
}

impl Tag {
    const ALL: [Self; 3] = [Self::Feature, Self::Improvement, Self::Other];

    fn label(self) -> &'static str {
        match self {
            Self::Feature => t("New feature"),
            Self::Improvement => t("Improvements"),
            Self::Other => t("Other"),
        }
    }

    fn color(self) -> Color32 {
        match self {
            Self::Feature => theme::green(),
            Self::Improvement => theme::orange(),
            Self::Other => theme::blue(),
        }
    }
}

/// The picture of an entry. All but the first are drawn live.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Media {
    /// The app in black and in cream, one sliding over the other.
    Looks,
    Typing,
    Sound,
    Wave,
    /// The new clocks, passing by.
    Clocks,
    Icons,
    Splash,
    Installer,
    /// Settings cards, one below the other.
    Cards,
}

struct Entry {
    /// Empty while not published.
    version: &'static str,
    title: &'static str,
    /// Year, month and day.
    date: (i32, u32, u32),
    channel: Channel,
    media: Media,
    summary: &'static str,
    changes: &'static [&'static str],
    tags: &'static [Tag],
}

/// Newest to oldest; the texts are keys of the i18n tables.
const ENTRIES: [Entry; 10] = [
    Entry {
        version: "",
        title: "Doom, screens and keys",
        date: (2026, 12, 29),
        channel: Channel::Beta,
        media: Media::Typing,
        summary: "DOOM runs on the keyboard screen, and the pages for screens, lights and keys got simpler.",
        changes: &[
            "Over 2.4G, lights and keys that did not arrive are sent again by themselves.",
            "The editor opens as soon as you add an image, with borders, brightness, contrast and saturation.",
            "The screen shortcuts moved to Settings > General, and the keyboard's screens to a menu.",
            "The keyboard test lists every key you pressed.",
            "Claude Code's hooks no longer open the app: once you quit it, it stays closed.",
            "Try without a keyboard: a button opens the app with a simulated GMK87.",
            "Meet Clawd: twelve new animated characters for Claude Code's hook, one for each state.",
        ],
        tags: &[Tag::Feature, Tag::Improvement],
    },
    Entry {
        version: "",
        title: "Factory means factory",
        date: (2026, 12, 24),
        channel: Channel::Beta,
        media: Media::Cards,
        summary: "Restoring the factory settings now also brings back the firmware your keyboard came with, from your first backup.",
        changes: &[
            "Settings > General is about the app: version, appearance, language and privacy.",
            "Settings > Updates is about the keyboard: details, firmware, lights, backups and factory settings.",
            "The settings cards are always one below the other.",
        ],
        tags: &[Tag::Feature, Tag::Improvement],
    },
    Entry {
        version: "0.3.2",
        title: "An installer with our colors",
        date: (2026, 12, 23),
        channel: Channel::Stable,
        media: Media::Installer,
        summary: "The installer is now a single screen, with the look of the app.",
        changes: &[
            "One button installs or updates. The terms, the shortcut and the folder are on the same screen.",
            "If the app is open, the installer waits for you to close it and continues by itself.",
        ],
        tags: &[Tag::Improvement],
    },
    Entry {
        version: "0.3.0",
        title: "A proper start",
        date: (2026, 12, 23),
        channel: Channel::Stable,
        media: Media::Splash,
        summary: "The app now has an installer and an opening screen.",
        changes: &[
            "The app always opens maximized, on the main monitor.",
            "The installer adds the Start menu shortcut and an uninstaller. The portable .exe is still available.",
            "If you agree, a crash leaves a report on your computer, and you decide whether to send it. You can change your mind in Settings.",
        ],
        tags: &[Tag::Feature],
    },
    Entry {
        version: "0.2.0",
        title: "Clocks worth looking at",
        date: (2026, 12, 22),
        channel: Channel::Stable,
        media: Media::Clocks,
        summary: "Eight clocks to write to the keyboard and five live ones, with seconds, processor and memory.",
        changes: &[
            "Choose what each clock shows: battery, date, connection, locks, seconds and system.",
            "The keyboard's own clocks also work without the cable and with the app closed.",
        ],
        tags: &[Tag::Feature],
    },
    Entry {
        version: "0.2.0",
        title: "Profiles with an icon, lights that rest",
        date: (2026, 12, 22),
        channel: Channel::Stable,
        media: Media::Icons,
        summary: "Pick an icon for each profile: games, work, video, design. And the lights can go off when nobody is using the computer.",
        changes: &[
            "Settings has the overall brightness and a switch for all the lights.",
            "Going back to factory settings now says exactly what is erased, and asks you to confirm.",
            "The Updates tab shows only the latest firmware, without the list of old versions.",
        ],
        tags: &[Tag::Feature, Tag::Improvement],
    },
    Entry {
        version: "0.2.0",
        title: "A new livery",
        date: (2026, 12, 22),
        channel: Channel::Stable,
        media: Media::Looks,
        summary: "The whole app was repainted: cream or black, with six racing stripes that move from page to page.",
        changes: &[
            "The drawn keyboard turns black or white with the theme.",
            "Menu, tabs, panels and pages now move smoothly.",
            "This changelog has pictures, search and filters.",
            "A red dot shows where there is an update to install.",
        ],
        tags: &[Tag::Feature, Tag::Improvement],
    },
    Entry {
        version: "0.2.0",
        title: "You decide what is saved",
        date: (2026, 12, 22),
        channel: Channel::Stable,
        media: Media::Typing,
        summary: "The \"Save changes\" button decides what is kept: lights and keys no longer save by themselves.",
        changes: &[
            "Keyboard test: only the keys already pressed light up, in green.",
            "Macros: only the ones you saved are listed, with a button to add more.",
            "Remapping shows the keyboard without the lighting effects.",
        ],
        tags: &[Tag::Improvement],
    },
    Entry {
        version: "0.2.0",
        title: "Your sound, in five styles",
        date: (2026, 12, 21),
        channel: Channel::Stable,
        media: Media::Sound,
        summary: "Five styles and a sensitivity for the Sound effect.",
        changes: &["The app is now called BetterGMK87."],
        tags: &[Tag::Feature, Tag::Other],
    },
    Entry {
        version: "0.1.0",
        title: "The first version",
        date: (2026, 12, 21),
        channel: Channel::Stable,
        media: Media::Wave,
        summary: "First version: lighting in layers, remapping, macros and profiles.",
        changes: &[
            "Screens, clocks and shortcuts that switch the screen.",
            "Hooks for Claude Code and Spotify.",
            "Keyboard test, typing test and the GMblocK minigame.",
            "Notice when a newer version of the app exists.",
        ],
        tags: &[Tag::Feature],
    },
];

pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn date_text((year, month, day): (i32, u32, u32)) -> String {
    let month = t(MONTHS[month.clamp(1, 12) as usize - 1]);
    tr!(
        "{month} {day}, {year}",
        month = month,
        day = day,
        year = year
    )
}

/// Search, filters and the pictures already loaded.
pub struct View {
    search: String,
    stable: bool,
    beta: bool,
    /// None chosen: every tag shows.
    tags: Vec<Tag>,
    looks: Option<[egui::TextureHandle; 2]>,
    keyboards: Option<[egui::TextureHandle; 2]>,
    clocks: Vec<egui::TextureHandle>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            search: String::new(),
            stable: true,
            beta: true,
            tags: Vec::new(),
            looks: None,
            keyboards: None,
            clocks: Vec::new(),
        }
    }
}

const FILTERS: f32 = 190.0;
const DATES: f32 = 120.0;
const RAIL: f32 = 40.0;
const TEXT: f32 = 620.0;

impl GmkApp {
    pub fn settings_changelog(&mut self, ui: &mut egui::Ui) {
        let view = &mut self.changelog;
        let area = ui.available_rect_before_wrap();
        // Dates on their own column only when there is room for the pictures too.
        let dates = area.width() > DATES + RAIL + FILTERS + 440.0;
        let side = area.with_min_x(area.right() - FILTERS);
        let mut filters = ui.new_child(egui::UiBuilder::new().id_salt("filters").max_rect(side));
        view.filters(&mut filters);
        let list = area.with_max_x(side.left() - 20.0);
        let mut list = ui.new_child(egui::UiBuilder::new().id_salt("entries").max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("changelog")
            .auto_shrink([false, false])
            .show(&mut list, |ui| view.entries(ui, dates));
    }
}

impl View {
    fn shows(&self, e: &Entry) -> bool {
        let channel = match e.channel {
            Channel::Stable => self.stable,
            Channel::Beta => self.beta,
        };
        let tag = self.tags.is_empty() || e.tags.iter().any(|t| self.tags.contains(t));
        let wanted = self.search.trim().to_lowercase();
        let found = || {
            [e.title, e.summary]
                .iter()
                .chain(e.changes)
                .map(|&text| t(text))
                .chain([e.version])
                .any(|text| text.to_lowercase().contains(&wanted))
        };
        channel && tag && (wanted.is_empty() || found())
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        let hint = RichText::new(t("Search")).color(theme::muted());
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .hint_text(hint)
                .margin(egui::Margin::symmetric(10, 7))
                .desired_width(170.0),
        );
        ui.add_space(12.0);
        theme::eyebrow(ui, t("Channel"));
        ui.checkbox(&mut self.stable, t("Stable"));
        ui.checkbox(&mut self.beta, t("Beta")).on_hover_text(t(
            "What is already in development and comes in the next version.",
        ));
        ui.add_space(12.0);
        theme::eyebrow(ui, t("Tags"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for tag in Tag::ALL {
                let on = self.tags.contains(&tag);
                if tag_pill(ui, tag, Some(on)).clicked() {
                    if on {
                        self.tags.retain(|t| *t != tag);
                    } else {
                        self.tags.push(tag);
                    }
                }
            }
        });
    }

    fn entries(&mut self, ui: &mut egui::Ui, dates: bool) {
        let indent = if dates { DATES + RAIL } else { RAIL * 0.7 };
        let rail = ui.max_rect().left() + indent - RAIL / 2.0;
        let width = (ui.available_width() - indent - 14.0).min(TEXT);
        let line = ui.painter().add(egui::Shape::Noop);
        let start = ui.cursor().top();
        let mut marks = Vec::new();
        for (i, e) in ENTRIES.iter().enumerate() {
            if !self.shows(e) {
                continue;
            }
            let top = ui.cursor().top();
            marks.push((top + 13.0, theme::STRIPES[i % theme::STRIPES.len()]));
            if dates {
                let font = egui::FontId::proportional(13.0);
                let p = ui.painter();
                let galley = p.layout(date_text(e.date), font, theme::muted(), DATES - 12.0);
                p.galley(pos2(ui.max_rect().left(), top + 5.0), galley, theme::muted());
            }
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.add_space(indent);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                    ui.set_width(width);
                    self.entry(ui, e, dates);
                });
            });
            ui.add_space(30.0);
        }
        if marks.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let text = t("Nothing found with these filters.");
                ui.label(RichText::new(text).color(theme::muted()));
            });
            return;
        }
        let path = [pos2(rail, start), pos2(rail, ui.cursor().top() - 30.0)];
        let dashes = egui::Shape::dashed_line(&path, Stroke::new(1.5, theme::line()), 4.0, 5.0);
        ui.painter().set(line, egui::Shape::Vec(dashes));
        for (y, color) in marks {
            ui.painter()
                .circle_filled(pos2(rail, y), 9.0, theme::glass());
            ui.painter().circle_filled(pos2(rail, y), 5.5, color);
        }
    }

    fn entry(&mut self, ui: &mut egui::Ui, e: &Entry, dates: bool) {
        let version = if e.version.is_empty() {
            t("Next version").to_string()
        } else {
            format!("v{}", e.version)
        };
        let title = format!("{version} - {}", t(e.title));
        ui.add(egui::Label::new(RichText::new(title).font(theme::legend(20.0))).wrap());
        if !dates {
            ui.label(
                RichText::new(date_text(e.date))
                    .small()
                    .color(theme::muted()),
            );
        }
        ui.add_space(2.0);
        self.picture(ui, e.media, ui.available_width());
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(t(e.summary)).color(theme::nav_text())).wrap());
        for &text in e.changes {
            ui.horizontal_top(|ui| {
                ui.label(RichText::new("•").color(theme::muted()));
                ui.add(egui::Label::new(RichText::new(t(text)).color(theme::muted())).wrap());
            });
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for tag in e.tags {
                tag_pill(ui, *tag, None);
            }
            if e.channel == Channel::Beta {
                theme::chip(ui, t("Beta"), theme::muted());
            }
        });
    }

    fn picture(&mut self, ui: &mut egui::Ui, media: Media, width: f32) {
        let height = if media == Media::Looks {
            1080.0 / 1550.0
        } else {
            0.44
        };
        let (rect, _) = ui.allocate_exact_size(vec2(width, width * height), Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        let ctx = ui.ctx().clone();
        let now = ctx.input(|i| i.time) as f32;
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
        match media {
            Media::Looks => {
                let looks = self.looks.get_or_insert_with(|| load_looks(&ctx));
                slide(ui, rect, looks, now);
            }
            Media::Clocks => {
                if self.clocks.is_empty() {
                    self.clocks = load_clocks(&ctx);
                }
                clocks(ui, rect, &self.clocks, now);
            }
            Media::Icons => icons(ui, rect, now),
            Media::Cards => cards(ui, rect, now),
            Media::Installer => {
                let keyboards = &mut self.keyboards;
                let keyboards = keyboards.get_or_insert_with(|| crate::app::keyboard_pictures(&ctx));
                let keyboard = &keyboards[usize::from(theme::is_light())];
                crate::setup_screen::hero(ui, rect, keyboard, now % 5.0 / 1.1);
            }
            Media::Splash => crate::splash::paint(ui.painter(), rect, now % 4.0),
            _ => scene(ui, rect, media, now),
        }
        let edge = Stroke::new(1.0, theme::line());
        ui.painter()
            .rect_stroke(rect, 12.0, edge, StrokeKind::Outside);
    }
}

fn load_looks(ctx: &egui::Context) -> [egui::TextureHandle; 2] {
    let load = |name: &str, jpg: &[u8]| {
        let img = image::load_from_memory(jpg).map(|i| i.to_rgb8());
        let img = img.unwrap_or_else(|_| image::RgbImage::new(1, 1));
        let size = [img.width() as usize, img.height() as usize];
        let img = egui::ColorImage::from_rgb(size, img.as_raw());
        ctx.load_texture(name, img, egui::TextureOptions::LINEAR)
    };
    [
        load(
            "look-black",
            include_bytes!("../../../assets/changelog/black.jpg"),
        ),
        load(
            "look-cream",
            include_bytes!("../../../assets/changelog/cream.jpg"),
        ),
    ]
}

fn load_clocks(ctx: &egui::Context) -> Vec<egui::TextureHandle> {
    use crate::clock_designs::{Design, Parts};
    use crate::clock_live::{render, LiveFace, Moment};
    let now = chrono::Local::now();
    let parts = Parts::default();
    let moment = Moment {
        now,
        load: crate::computer::Load { cpu: 34, memory: 61 },
        battery: Some((90, false)),
    };
    let own = |d: Design| {
        crate::clock_face::preview(&d.build(&parts), now.naive_local(), 0, 6)
    };
    let live = |f| crate::nowplaying::on_video(&render(f, &parts, &moment));
    [
        own(Design::Sunset),
        live(LiveFace::Orbit),
        own(Design::Livery),
        live(LiveFace::Tachometer),
        own(Design::Neon),
        own(Design::Flip),
    ]
    .iter()
    .enumerate()
    .map(|(i, img)| crate::app::texture(ctx, &format!("changelog-clock-{i}"), img))
    .collect()
}

/// The stripes, behind what an entry shows.
fn backdrop(p: &egui::Painter, rect: Rect) {
    p.rect_filled(rect, 12.0, theme::back());
    let livery = theme::Livery {
        top: rect.center().y - rect.height() * 0.2,
        stripe: rect.height() * 0.4 / 6.0,
        bend: rect.right() - rect.width() * 0.09,
        angle: 0.55,
    };
    theme::stripes(p, rect, livery, 1.0);
}

/// Middles of `count` things of width `each` passing by without end.
fn passing(rect: Rect, each: f32, count: usize, now: f32) -> impl Iterator<Item = (usize, f32)> {
    let whole = each * count as f32;
    let around = (rect.width() / whole).ceil() as usize + 1;
    let start = rect.left() - (now * 26.0).rem_euclid(whole);
    (0..count * around)
        .map(move |i| (i % count, start + each * (i as f32 + 0.5)))
        .filter(move |(_, x)| x + each > rect.left() && x - each < rect.right())
}

fn clocks(ui: &egui::Ui, rect: Rect, textures: &[egui::TextureHandle], now: f32) {
    let clip = rect.intersect(ui.clip_rect());
    let p = ui.painter().with_clip_rect(clip);
    backdrop(&p, rect);
    let size = vec2(240.0, 135.0) * (rect.height() * 0.62 / 135.0);
    for (i, x) in passing(rect, size.x + 18.0, textures.len(), now) {
        let at = Rect::from_center_size(pos2(x, rect.center().y), size);
        p.rect_filled(at.expand(5.0), 13.0, Color32::from_gray(18));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(textures[i].id(), at, uv, Color32::WHITE);
    }
}

fn icons(ui: &egui::Ui, rect: Rect, now: f32) {
    let clip = rect.intersect(ui.clip_rect());
    let p = ui.painter().with_clip_rect(clip);
    backdrop(&p, rect);
    let all: Vec<_> = crate::profile_icons::GROUPS
        .iter()
        .flat_map(|g| g.1.iter().copied())
        .collect();
    let half = all.len() / 2;
    let size = rect.height() * 0.34;
    for (row, list) in [&all[..half], &all[half..]].into_iter().enumerate() {
        let y = rect.center().y + (row as f32 - 0.5) * size * 1.2;
        // The two rows go at different speeds.
        let time = now * (1.0 + 0.5 * row as f32);
        for (i, x) in passing(rect, size * 1.2, list.len(), time) {
            crate::profile_icons::badge(&p, pos2(x, y), size, list[i], (i + row) % 3 == 0);
        }
    }
}

/// A column of settings cards scrolling up without end.
fn cards(ui: &egui::Ui, rect: Rect, now: f32) {
    let clip = rect.intersect(ui.clip_rect());
    let p = ui.painter().with_clip_rect(clip);
    backdrop(&p, rect);
    let each = rect.height() * 0.42;
    let left = rect.left() + rect.width() * 0.2;
    let size = vec2(rect.width() * 0.6, each * 0.82);
    let moved = now * 0.25;
    for row in 0..4 {
        let y = rect.top() + (row as f32 - moved.fract()) * each;
        let card = Rect::from_min_size(pos2(left, y), size);
        p.rect_filled(card, 10.0, theme::glass());
        let edge = Stroke::new(1.0, theme::line());
        p.rect_stroke(card, 10.0, edge, StrokeKind::Inside);
        let color = theme::STRIPES[(row + moved as usize) % theme::STRIPES.len()];
        let inside = card.shrink(size.y * 0.2);
        for (i, wide) in [0.28, 0.72, 0.5].into_iter().enumerate() {
            let at = inside.min + vec2(0.0, i as f32 * inside.height() * 0.4);
            let bar = Rect::from_min_size(at, vec2(inside.width() * wide, inside.height() * 0.16));
            p.rect_filled(bar, 3.0, if i == 0 { color } else { theme::line() });
        }
    }
}

/// Goes from 0 to 1 and back, resting at both ends.
fn sway(now: f32, period: f32) -> f32 {
    let wave = 0.5 - 0.5 * (now / period * std::f32::consts::TAU).cos();
    let x = ((wave - 0.15) / 0.7).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn slide(ui: &egui::Ui, rect: Rect, looks: &[egui::TextureHandle; 2], now: f32) {
    let split = rect.left() + rect.width() * (0.03 + 0.94 * sway(now, 8.0));
    let paint = |texture: &egui::TextureHandle, area: Rect, left: bool| {
        let u = |x: f32| (x - rect.left()) / rect.width();
        let uv = Rect::from_min_max(pos2(u(area.left()), 0.0), pos2(u(area.right()), 1.0));
        let (l, r) = if left { (12, 0) } else { (0, 12) };
        egui::Image::new((texture.id(), area.size()))
            .uv(uv)
            .corner_radius(egui::CornerRadius {
                nw: l,
                sw: l,
                ne: r,
                se: r,
            })
            .paint_at(ui, area);
    };
    paint(&looks[0], rect.with_max_x(split), true);
    paint(&looks[1], rect.with_min_x(split), false);
    ui.painter()
        .vline(split, rect.y_range(), Stroke::new(3.0, theme::STRIPES[2]));
}

/// B E T T E R G M K 8 7, as positions on the keyboard.
const TYPED: [u8; 11] = [66, 33, 35, 35, 33, 34, 50, 68, 53, 23, 22];

/// The drawn keyboard over the stripes, doing what the entry tells.
fn scene(ui: &mut egui::Ui, rect: Rect, media: Media, now: f32) {
    let p = ui.painter();
    backdrop(p, rect);
    let width = (rect.width() * 0.84).min(rect.height() * 0.84 / board::height_for(1.0));
    let area = Rect::from_center_size(rect.center(), vec2(width, board::height_for(width)));

    // One key every 0.3 s, then a rest with all of them lit.
    let step = (now % 5.0 / 0.3) as usize;
    let typed = &TYPED[..step.min(TYPED.len())];
    let mut lights = [Color32::BLACK; LEDS];
    for key in board::keys() {
        let Some(led) = key.led else { continue };
        let (x, y) = key.center();
        lights[usize::from(led)] = match media {
            Media::Typing if typed.contains(&key.position) => Color32::from_rgb(40, 220, 90),
            Media::Sound => {
                let beat = (now * 5.2).sin().abs() * (now * 1.3).cos().abs();
                let bar = 0.25 + 0.75 * (0.5 + 0.5 * (x * 0.9 + now * 3.1).sin()) * (0.4 + beat);
                let depth = y / board::HEIGHT_KEYS;
                if 1.0 - depth < bar {
                    theme::STRIPES[((depth * 6.0) as usize).min(5)]
                } else {
                    Color32::BLACK
                }
            }
            Media::Wave => {
                let hue = (x / board::WIDTH_KEYS - now * 0.25).rem_euclid(1.0);
                egui::ecolor::Hsva::new(hue, 1.0, 1.0, 1.0).into()
            }
            _ => Color32::BLACK,
        };
    }
    let pressing = media == Media::Typing && step <= TYPED.len();
    let held = |k: u8| pressing && typed.last() == Some(&k);
    let view = board::View {
        lights: &lights,
        labels: &|k| keycodes::short(keycodes::FACTORY[usize::from(k)]),
        selected: None,
        locked: false,
        changed: &|_| false,
        held: &held,
        screen: None,
        clock: "12:00".into(),
        side: None,
        white: theme::is_light(),
        still: true,
        knob_turn: 0.0,
    };
    let salt = ("changelog_board", media as u8);
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(salt).max_rect(area));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    board::show(&mut child, width, &view);
}

/// `on` is `None` for a tag that only informs.
fn tag_pill(ui: &mut egui::Ui, tag: Tag, on: Option<bool>) -> egui::Response {
    let color = tag.color();
    let text = tag.label();
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        theme::legend(11.5),
        Color32::PLACEHOLDER,
    );
    let sense = if on.is_some() {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(18.0, 9.0), sense);
    let chosen = on == Some(true);
    if on.is_some() {
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::CheckBox, true, chosen, text)
        });
    }
    let filled = ui
        .ctx()
        .animate_bool_with_time(response.id, chosen, 0.14);
    let p = ui.painter();
    let base = if response.hovered() && on.is_some() {
        0.26
    } else {
        0.15
    };
    p.rect_filled(
        rect,
        8.0,
        color.gamma_multiply(base + (1.0 - base) * filled),
    );
    let ink = color.lerp_to_gamma(theme::back(), filled);
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
    if response.has_focus() {
        let ring = Stroke::new(1.0, theme::muted());
        p.rect_stroke(rect, 8.0, ring, StrokeKind::Outside);
    }
    if on.is_some() {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_translated() {
        let texts = ENTRIES
            .iter()
            .flat_map(|e| [e.title, e.summary].into_iter().chain(e.changes.iter().copied()))
            .chain(MONTHS);
        for text in texts {
            let [en, pt, zh] = crate::i18n::in_all(text);
            assert!(en != pt && en != zh, "not translated: {text}");
        }
    }

    #[test]
    fn the_current_version_is_listed() {
        let current = env!("CARGO_PKG_VERSION");
        let listed = ENTRIES.iter().any(|e| e.version == current);
        assert!(listed, "add {current} to ENTRIES");
        assert!(
            ENTRIES.windows(2).all(|e| e[0].date >= e[1].date),
            "newest first"
        );
    }

    #[test]
    fn filters_combine() {
        let shown = |v: &View| ENTRIES.iter().filter(|e| v.shows(e)).count();
        let mut v = View::default();
        assert_eq!(shown(&v), ENTRIES.len());
        let beta = ENTRIES.iter().filter(|e| e.channel == Channel::Beta).count();
        v.stable = false;
        assert_eq!(shown(&v), beta);
        (v.stable, v.beta) = (true, false);
        assert_eq!(shown(&v), ENTRIES.len() - beta);
        v.tags = vec![Tag::Other];
        assert_eq!(shown(&v), 1);
        v.beta = true;
        v.tags.clear();
        v.search = " gmblock ".into();
        assert_eq!(shown(&v), 1);
    }
}
