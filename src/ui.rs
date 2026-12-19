use crate::{gpu::placement, media::Kind, Clip};
use egui::*;
const BG: Color32 = Color32::from_rgb(16, 18, 25);
const PANEL: Color32 = Color32::from_rgb(35, 38, 49);
const DIM: Color32 = Color32::from_rgb(160, 166, 186);
const INK: Color32 = Color32::from_rgb(244, 245, 251);
const ACC: Color32 = Color32::from_rgb(173, 162, 255);
const MINT: Color32 = Color32::from_rgb(112, 229, 190);
#[derive(Default, Copy, Clone, PartialEq)]
pub enum Action {
    #[default]
    None,
    Open,
    Apply,
    Stop,
    Sample,
    Quit,
}
fn text(p: &Painter, pos: Pos2, align: Align2, label: &str, size: f32, color: Color32) {
    p.text(pos, align, label, FontId::proportional(size), color);
}
fn button(ui: &mut Ui, r: Rect, name: &str, primary: bool, enabled: bool) -> bool {
    let resp = ui.interact(
        r,
        Id::new(name),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let hot = enabled && resp.hovered();
    if hot {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let color = if primary && enabled { ACC } else { PANEL };
    ui.painter().rect_filled(
        r,
        9.,
        if hot {
            color.gamma_multiply(1.16)
        } else {
            color
        },
    );
    text(
        ui.painter(),
        r.center(),
        Align2::CENTER_CENTER,
        name,
        14.,
        if !enabled {
            Color32::from_gray(108)
        } else if primary {
            BG
        } else {
            INK
        },
    );
    enabled && resp.clicked()
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn time(t: f64) -> String {
    let s = t as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}
pub fn show(
    ctx: &Context,
    clip: &mut Clip,
    active: Option<&str>,
    same: bool,
    error: &str,
    aspect: f32,
    prefs: &mut crate::settings::Preferences,
) -> Action {
    let mut action = Action::None;
    CentralPanel::default()
        .frame(Frame::none().fill(BG))
        .show(ctx, |ui| {
            let p = ui.painter().clone();
            let w = ui.max_rect().width();
            let h = ui.max_rect().height();
            let logo = ctx.data_mut(|data| data.get_temp::<TextureHandle>(Id::new("arc-logo")));
            if let Some(logo) = logo {
                p.image(
                    logo.id(),
                    rect(20., 6., 52., 52.),
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            text(
                &p,
                pos2(83., 32.),
                Align2::LEFT_CENTER,
                "Live wallpaper",
                15.,
                DIM,
            );
            if button(ui, rect(w - 372., 15., 94., 36.), "Settings", false, true) {
                prefs.show = !prefs.show;
            }
            if button(ui, rect(w - 268., 15., 104., 36.), "Demo", false, true) {
                action = Action::Sample
            }
            if button(
                ui,
                rect(w - 154., 15., 130., 36.),
                "+  Open file",
                false,
                true,
            ) {
                action = Action::Open
            }
            let stage = rect(24., 67., w - 48., h - 254.);
            p.rect_filled(stage, 12., Color32::BLACK);
            let (screen, _) = placement(stage, [(aspect * 1000.) as u32, 1000], false);
            if let Some(img) = &clip.image {
                let (r, uv) = placement(screen, img.size, clip.fill);
                p.image(img.id, r, uv, Color32::WHITE);
            } else {
                text(
                    &p,
                    stage.center(),
                    Align2::CENTER_CENTER,
                    if error.is_empty() {
                        "Loading preview…"
                    } else {
                        "Drop another file here"
                    },
                    18.,
                    DIM,
                );
            }
            p.rect_stroke(
                stage,
                12.,
                Stroke::new(1.0_f32, Color32::from_white_alpha(20)),
            );
            let badge = rect(37., 80., if same { 87. } else { 94. }, 25.);
            p.rect_filled(badge, 7., Color32::from_black_alpha(165));
            p.circle_filled(
                badge.left_center() + vec2(13., 0.),
                3.5,
                if same { MINT } else { ACC },
            );
            text(
                &p,
                badge.left_center() + vec2(24., 0.),
                Align2::LEFT_CENTER,
                if same { "DESKTOP" } else { "PREVIEW" },
                11.,
                INK,
            );
            let y = stage.bottom() + 16.;
            let name = clip.media.name.as_str();
            let title = p.with_clip_rect(rect(24., y, w - 300., 29.));
            text(
                &title,
                pos2(24., y + 12.),
                Align2::LEFT_CENTER,
                name,
                19.,
                INK,
            );
            let kind = match clip.media.kind {
                Kind::Picture => "Picture",
                Kind::Gif => "Animated GIF",
                Kind::Movie => "Video",
            };
            let size = clip
                .image
                .as_ref()
                .map(|img| format!("   /   {} × {}", img.size[0], img.size[1]))
                .unwrap_or_default();
            text(
                &p,
                pos2(24., y + 37.),
                Align2::LEFT_CENTER,
                &format!("{kind}{size}"),
                13.,
                DIM,
            );
            text(
                &p,
                pos2(w - 222., y + 23.),
                Align2::LEFT_CENTER,
                "Sizing",
                14.,
                DIM,
            );
            if button(
                ui,
                rect(w - 165., y + 5., 68., 36.),
                "Fill",
                clip.fill,
                true,
            ) {
                clip.fill = true
            }
            if button(ui, rect(w - 92., y + 5., 68., 36.), "Fit", !clip.fill, true) {
                clip.fill = false
            }
            let y = y + 57.;
            if clip.media.kind != Kind::Picture {
                let mut s = clip.media.feed.lock().unwrap();
                let c = s.controls;
                let ready = clip.image.is_some();
                if button(
                    ui,
                    rect(24., y, 75., 34.),
                    if c.playing { "Pause" } else { "Play" },
                    false,
                    ready,
                ) || ctx.input(|i| i.key_pressed(Key::Space))
                {
                    s.toggle();
                }
                let movie = clip.media.kind == Kind::Movie;
                let end = w - if movie { 280. } else { 184. };
                let bar = rect(115., y + 7., end - 115., 20.);
                let resp = ui.interact(bar, Id::new("scrub"), Sense::click_and_drag());
                if resp.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand)
                }
                let dur = s.duration;
                let frac = (s.position / dur.max(0.001)).clamp(0., 1.) as f32;
                let track = rect(bar.left(), y + 15., bar.width(), 4.);
                p.rect_filled(track, 2., PANEL);
                p.rect_filled(
                    rect(track.left(), track.top(), track.width() * frac, 4.),
                    2.,
                    ACC,
                );
                p.circle_filled(pos2(track.left() + track.width() * frac, y + 17.), 5., ACC);
                if let Some(pt) = resp.interact_pointer_pos() {
                    s.jump(dur * ((pt.x - bar.left()) / bar.width()) as f64);
                }
                text(
                    &p,
                    pos2(end + 14., y + 17.),
                    Align2::LEFT_CENTER,
                    &format!("{}  /  {}", time(s.position), time(dur)),
                    13.,
                    DIM,
                );
                if movie
                    && button(
                        ui,
                        rect(w - 114., y, 90., 34.),
                        if c.muted { "Unmute" } else { "Mute" },
                        false,
                        ready,
                    )
                {
                    s.controls.muted = !c.muted;
                }
            } else {
                text(
                    &p,
                    pos2(24., y + 16.),
                    Align2::LEFT_CENTER,
                    "Drop a picture, GIF or video here to preview it.",
                    14.,
                    DIM,
                );
            }
            p.hline(24. ..=w - 24., h - 65., Stroke::new(1.0_f32, PANEL));
            let info = p.with_clip_rect(rect(20., h - 62., w - 340., 61.));
            let (msg, color) = if !error.is_empty() {
                (error.to_owned(), Color32::from_rgb(255, 154, 158))
            } else if let Some(name) = active {
                (format!("Live  ·  {name}"), MINT)
            } else {
                ("Drop media here  ·  All displays".into(), DIM)
            };
            info.circle_filled(pos2(29., h - 33.), 4., color);
            let label = rect(41., h - 54., w - 360., 42.);
            text(
                &info,
                label.left_center(),
                Align2::LEFT_CENTER,
                &msg,
                14.,
                color,
            );
            ui.interact(label, Id::new("status"), Sense::hover())
                .on_hover_text(msg);
            if button(
                ui,
                rect(w - 300., h - 53., 96., 40.),
                "Stop",
                false,
                active.is_some(),
            ) {
                action = Action::Stop
            }
            if button(
                ui,
                rect(w - 194., h - 53., 170., 40.),
                if same { "Applied" } else { "Apply wallpaper" },
                true,
                !same && clip.image.is_some(),
            ) {
                action = Action::Apply
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::O)) {
                action = Action::Open
            }
            if ctx.input(|i| i.key_pressed(Key::Enter)) && clip.image.is_some() && !same {
                action = Action::Apply
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) && active.is_some() {
                action = Action::Stop
            }
            if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Q)) {
                action = Action::Quit
            }
            if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
                p.rect_filled(stage, 12., Color32::from_black_alpha(190));
                p.rect_stroke(stage, 12., Stroke::new(2.0_f32, ACC));
                text(
                    &p,
                    stage.center(),
                    Align2::CENTER_CENTER,
                    "Drop to preview",
                    21.,
                    INK,
                );
            }
        });
    if prefs.show {
        let mut open = true;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                ui.set_min_width(310.);
                ui.spacing_mut().item_spacing = vec2(10., 12.);
                let mut startup = prefs.startup;
                let mut close = prefs.close;
                ui.add_space(4.);
                if ui
                    .add_enabled(
                        !prefs.measure,
                        Checkbox::new(&mut startup, "Start Arc at Windows sign-in"),
                    )
                    .changed()
                {
                    if let Err(e) = prefs.toggle_startup() {
                        prefs.notice = e.to_string()
                    } else {
                        prefs.notice.clear()
                    }
                }
                ui.label(
                    RichText::new("Restores your last applied wallpaper in the tray.").color(DIM),
                );
                if ui.checkbox(&mut close, "Close to system tray").changed() {
                    if let Err(e) = prefs.toggle_close() {
                        prefs.notice = e.to_string()
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(
                        prefs.available,
                        Button::new("Hide in tray   ·   Ctrl+H").min_size(vec2(300., 32.)),
                    )
                    .clicked()
                {
                    prefs.hide = true;
                }
                ui.label("Right-click the tray icon for controls or Exit.");
                if !prefs.available {
                    ui.colored_label(ACC, "Waiting for the Windows tray...");
                }
                if !prefs.notice.is_empty() {
                    ui.colored_label(ACC, &prefs.notice);
                }
            });
        prefs.show = open && !prefs.hide;
    }
    if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::H)) && prefs.available {
        prefs.hide = true;
        prefs.show = false;
    }
    action
}
