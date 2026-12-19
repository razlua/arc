use crate::{
    desktop::Desktop,
    gpu::{self, Gpu, Image},
    media::{Kind, Media},
    settings::{Preferences, Saved},
    tray,
    ui::{self, Action},
};
use anyhow::Result;
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use winit::{
    dpi::{LogicalSize, PhysicalSize},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows},
    window::WindowBuilder,
};
pub struct Clip {
    pub path: Option<PathBuf>,
    pub media: Media,
    pub fill: bool,
    pub image: Option<Image>,
}
impl Clip {
    fn new(
        path: Option<PathBuf>,
        fill: bool,
        g: &Gpu,
        wake: &winit::event_loop::EventLoopProxy<()>,
    ) -> Result<Self> {
        Ok(Self {
            path: path.clone(),
            media: Media::open(path, g.uploader(), wake.clone())?,
            fill,
            image: None,
        })
    }
    fn update(&mut self, g: &mut Gpu) -> bool {
        let p = self.media.feed.lock().unwrap().frame.take();
        if let Some(p) = p {
            g.attach(&mut self.image, p);
            true
        } else {
            false
        }
    }
    fn running(&self) -> bool {
        let f = self.media.feed.lock().unwrap();
        f.error.is_none()
            && (f.frames == 0 || self.media.kind != Kind::Picture && f.controls.playing)
    }
}
pub fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut arg = args.next();
    let measure = arg.as_deref() == Some(std::ffi::OsStr::new("--measure"));
    if measure {
        arg = args.next()
    }
    let startup = arg.as_deref() == Some(std::ffi::OsStr::new("--startup"));
    let file = if startup {
        None
    } else {
        arg.map(std::path::absolute).transpose()?
    };
    let Some(mut tray) = tray::Tray::start(startup, file.as_deref())? else {
        return Ok(());
    };
    let mut prefs = Preferences::read(measure);
    prefs.available = tray.ready;
    let last = if measure && startup {
        Some(Saved {
            path: args.next().map(std::path::absolute).transpose()?,
            ..Default::default()
        })
    } else if startup {
        prefs.saved.clone()
    } else {
        None
    };
    let mut hidden = startup && tray.ready;
    let events = EventLoop::new()?;
    let window = Arc::new(
        WindowBuilder::new()
            .with_active(!measure && !startup)
            .with_visible(!hidden)
            .with_title("Arc  ·  Live wallpaper")
            .with_window_icon(
                winit::window::Icon::from_resource(101, Some(PhysicalSize::new(16, 16))).ok(),
            )
            .with_taskbar_icon(
                winit::window::Icon::from_resource(101, Some(PhysicalSize::new(48, 48))).ok(),
            )
            .with_inner_size(LogicalSize::new(860., 710.))
            .with_min_inner_size(LogicalSize::new(640., 490.))
            .build(&events)?,
    );
    let ctx = egui::Context::default();
    let logo = image::load_from_memory(include_bytes!("../assets/Arc.png"))?.into_rgba8();
    let logo = ctx.load_texture(
        "Arc",
        egui::ColorImage::from_rgba_unmultiplied(
            [logo.width() as usize, logo.height() as usize],
            &logo,
        ),
        egui::TextureOptions::LINEAR,
    );
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("arc-logo"), logo));
    let mut state = egui_winit::State::new(
        ctx.clone(),
        egui::ViewportId::ROOT,
        &*window,
        Some(window.scale_factor() as f32),
        None,
    );
    let initial = last.as_ref().and_then(|s| s.path.clone()).or(file);
    let photo = initial
        .as_ref()
        .and_then(|p| p.extension())
        .is_some_and(|ext| {
            matches!(
                ext.to_string_lossy().to_ascii_lowercase().as_str(),
                "gif" | "jpeg" | "jpg" | "png" | "tif" | "tiff" | "webp" | "bmp"
            )
        })
        || (startup && initial.is_none());
    let wake = events.create_proxy();
    let (mut g, target) = pollster::block_on(Gpu::new(window.clone(), photo))?;
    let mut main = Some(target);
    let mut error = String::new();
    let mut restore = last.is_some() || measure;
    let mut clip =
        Clip::new(initial, !last.as_ref().is_some_and(|s| s.fit), &g, &wake).or_else(|e| {
            error = e.to_string();
            restore = false;
            Clip::new(None, true, &g, &wake)
        })?;
    if startup && !restore {
        clip.media.feed.lock().unwrap().controls.playing = false;
    }
    let mut attempts = 0;
    let mut retry = Instant::now();
    let (mut frames, mut previews) = (0usize, 0usize);
    let mut tray_retry = Instant::now();
    let mut old: Option<Clip> = None;
    let mut desk: Option<Desktop> = None;
    let mut dirty = true;
    let mut desktop_dirty = false;
    let mut load = None;
    let mut check = Instant::now();
    let mut action = Action::None;
    let mut minimized = false;
    let aspect = window
        .primary_monitor()
        .map(|m| m.size())
        .map(|s| s.width as f32 / s.height as f32)
        .unwrap_or(16. / 9.);
    events.run(move |event, el| match event {
        Event::WindowEvent { event, window_id } if window_id == window.id() => {
            let response = state.on_window_event(&window, &event);
            if response.repaint {
                dirty = true;
            }
            match event {
                WindowEvent::CloseRequested if prefs.close && tray.ready => {
                    window.set_visible(false);
                    hidden = true;
                }
                WindowEvent::CloseRequested => {
                    desk.take();
                    el.exit();
                }
                WindowEvent::DroppedFile(p) => load = Some(Some(p)),
                WindowEvent::Resized(sz) => {
                    minimized =
                        sz.width == 0 || sz.height == 0 || window.is_minimized() == Some(true);
                    if let Some(main) = main.as_mut().filter(|_| !minimized) {
                        main.cfg.width = sz.width;
                        main.cfg.height = sz.height;
                        main.surface.configure(&g.device, &main.cfg);
                        dirty = true;
                    }
                }
                WindowEvent::RedrawRequested if !minimized && !hidden => {
                    if main.is_none() {
                        let sz = window.inner_size();
                        main = match g
                            .instance
                            .create_surface(window.clone())
                            .map_err(anyhow::Error::from)
                            .and_then(|surface| g.target(surface, sz.width, sz.height))
                        {
                            Ok(t) => Some(t),
                            Err(e) => {
                                error = e.to_string();
                                return;
                            }
                        };
                    }
                    dirty = false;
                    let active = desk
                        .as_ref()
                        .map(|_| old.as_ref().unwrap_or(&clip).media.name.clone());
                    let same = desk.is_some() && old.is_none();
                    let before = clip.fill;
                    let out = ctx.run(state.take_egui_input(&window), |c| {
                        action = ui::show(
                            c,
                            &mut clip,
                            active.as_deref(),
                            same,
                            &error,
                            aspect,
                            &mut prefs,
                        );
                    });
                    if same && before != clip.fill {
                        desktop_dirty = true
                    }
                    state.handle_platform_output(&window, out.platform_output);
                    let jobs = ctx.tessellate(out.shapes, out.pixels_per_point);
                    g.update(&out.textures_delta);
                    previews += 1;
                    if let Err(e) = g.draw(main.as_ref().unwrap(), &jobs, out.pixels_per_point) {
                        error = e.to_string();
                    }
                    for id in out.textures_delta.free {
                        g.painter.free_texture(&id)
                    }
                    if ctx.has_requested_repaint() {
                        dirty = true
                    }
                }
                _ => {}
            }
        }
        Event::AboutToWait => {
            while let Some(cmd) = tray::next() {
                match cmd {
                    tray::Event::Show | tray::Event::Open(_) => {
                        if let tray::Event::Open(p) = cmd {
                            load = Some(Some(p));
                        }
                        hidden = false;
                        minimized = false;
                        window.set_visible(true);
                        window.set_minimized(false);
                        window.focus_window();
                        dirty = true;
                    }
                    tray::Event::Hide => {
                        prefs.hide = true;
                    }
                    tray::Event::Stop => {
                        restore = false;
                        action = Action::Stop;
                    }
                    tray::Event::Quit => {
                        desk.take();
                        el.exit();
                        return;
                    }
                    tray::Event::Toggle => {
                        let c = old.as_ref().unwrap_or(&clip);
                        if c.media.kind != Kind::Picture {
                            c.media.feed.lock().unwrap().toggle();
                            dirty = true;
                        }
                    }
                    tray::Event::Menu => {
                        let c = old.as_ref().unwrap_or(&clip);
                        let playing = c.media.feed.lock().unwrap().controls.playing;
                        tray.menu(desk.is_some(), playing, c.media.kind != Kind::Picture);
                    }
                    tray::Event::Restart => {
                        tray.install();
                        prefs.available = tray.ready;
                    }
                }
            }
            if !tray.ready && tray_retry.elapsed() > Duration::from_secs(2) {
                tray_retry = Instant::now();
                tray.install();
                prefs.available = tray.ready;
                if !tray.ready && hidden {
                    window.set_visible(true);
                    hidden = false;
                }
            }
            if prefs.hide {
                prefs.hide = false;
                if tray.ready {
                    hidden = true;
                    window.set_visible(false);
                }
            }
            if restore
                && action == Action::None
                && load.is_none()
                && clip.image.is_some()
                && Instant::now() >= retry
            {
                action = Action::Apply;
            }
            if action != Action::None {
                dirty = true
            }
            match std::mem::take(&mut action) {
                Action::Open => {
                    if let Some(p) = rfd::FileDialog::new()
                        .add_filter("Pictures, GIFs and movies", crate::media::EXTENSIONS)
                        .pick_file()
                    {
                        load = Some(Some(p));
                    }
                }
                Action::Sample => load = Some(None),
                Action::Apply => {
                    if desk.is_none() {
                        match Desktop::create(&g, el, measure) {
                            Ok(d) => desk = Some(d),
                            Err(e) => {
                                error = format!("{e:#}");
                                if restore {
                                    attempts += 1;
                                    retry = Instant::now() + Duration::from_secs(1);
                                    if attempts >= 15 {
                                        restore = false;
                                        clip.media.feed.lock().unwrap().controls.playing = false;
                                    }
                                }
                            }
                        }
                    }
                    if desk.is_some() {
                        if let Some(mut c) = old.take() {
                            g.release(&mut c.image);
                        }
                        if restore && last.as_ref().is_some_and(|s| s.sound) {
                            clip.media.feed.lock().unwrap().controls.muted = false;
                        }
                        restore = false;
                        clip.media.feed.lock().unwrap().controls.playing = true;
                        error.clear();
                        desktop_dirty = true;
                    }
                }
                Action::Stop => {
                    desk.take();
                    if let Some(mut c) = old.take() {
                        g.release(&mut c.image);
                    } else {
                        let mut f = clip.media.feed.lock().unwrap();
                        f.controls.playing = false;
                        f.controls.muted = true;
                    }
                }
                Action::Quit => {
                    desk.take();
                    el.exit();
                    return;
                }
                Action::None => {}
            }
            if let Some(path) = load.take() {
                restore = false;
                match Clip::new(path, clip.fill, &g, &wake) {
                    Ok(c) => {
                        let mut last = std::mem::replace(&mut clip, c);
                        if desk.is_some() && old.is_none() {
                            old = Some(last)
                        } else {
                            g.release(&mut last.image)
                        }
                        error.clear();
                    }
                    Err(e) => error = e.to_string(),
                }
                dirty = true;
            }
            if check.elapsed() > Duration::from_secs(1) {
                if desk.as_ref().is_some_and(|d| !d.valid()) {
                    desk.take();
                    if let Some(mut c) = old.take() {
                        g.release(&mut c.image)
                    }
                    error = "Desktop changed. Apply again.".into();
                    dirty = true;
                }
                check = Instant::now();
            }
            if let Some(ref mut c) = old {
                desktop_dirty |= c.update(&mut g);
            }
            if hidden {
                main.take();
            }
            if clip.update(&mut g) {
                // With no visible preview or desktop draw, drain pending uploads
                // instead of retaining one staging buffer per preview frame.
                if (hidden || minimized) && (desk.is_none() || old.is_some()) {
                    g.flush();
                }
                dirty = true;
                if old.is_none() {
                    desktop_dirty = true
                }
            }
            {
                let s = clip.media.feed.lock().unwrap();
                if let Some(e) = &s.error {
                    restore = false;
                    if error != *e {
                        error = e.clone();
                        dirty = true;
                    }
                }
            }
            if desktop_dirty {
                if let Some(d) = &desk {
                    let c = old.as_ref().unwrap_or(&clip);
                    if let Some(img) = &c.image {
                        frames += 1;
                        if let Err(e) =
                            g.draw(&d.target, &gpu::wallpaper(&d.monitors, img, c.fill), 1.)
                        {
                            error = format!("Wallpaper stopped: {e}");
                            desk.take();
                            if let Some(mut c) = old.take() {
                                g.release(&mut c.image);
                            }
                            dirty = true;
                        }
                    }
                }
                desktop_dirty = false;
            }
            if desk.is_some() && old.is_none() && !measure {
                let sound = !clip.media.feed.lock().unwrap().controls.muted;
                if let Err(e) = prefs.remember(Saved {
                    path: clip.path.clone(),
                    fit: !clip.fill,
                    sound,
                }) {
                    error = format!("Could not save settings: {e}");
                }
            }
            if measure {
                tray.metrics(frames, previews);
            }
            if dirty && !minimized && !hidden {
                window.request_redraw();
            }
            let playing = clip.running() || old.as_ref().is_some_and(Clip::running);
            el.set_control_flow(ControlFlow::WaitUntil(
                Instant::now()
                    + Duration::from_millis(if playing {
                        100
                    } else if desk.is_some() {
                        250
                    } else {
                        100
                    }),
            ));
        }
        _ => {}
    })?;
    Ok(())
}
