use crate::gpu::{Gpu, Target};
use anyhow::{ensure, Context, Result};
use egui::{pos2, vec2, Rect};
use std::num::NonZeroIsize;
use windows::{
    core::w,
    Win32::{Foundation::*, UI::WindowsAndMessaging::*},
};
use winit::{
    event_loop::EventLoopWindowTarget,
    raw_window_handle::{
        RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    },
};

struct Child(HWND);
impl Drop for Child {
    fn drop(&mut self) {
        unsafe {
            if IsWindow(self.0).as_bool() {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}
// The surface must drop before its HWND.
pub struct Desktop {
    pub target: Target,
    pub monitors: Vec<Rect>,
    child: Child,
    parent: HWND,
    icons: HWND,
    raised: bool,
    anchor: HWND,
    worker: Option<HWND>,
}
impl Desktop {
    pub fn valid(&self) -> bool {
        unsafe {
            IsWindow(self.child.0).as_bool()
                && IsWindow(self.icons).as_bool()
                && GetParent(self.child.0).ok() == Some(self.parent)
                && IsWindowVisible(self.child.0).as_bool()
                && (!self.raised
                    || (GetWindow(self.child.0, GW_HWNDPREV).ok() == Some(self.anchor)
                        && self.worker.is_some_and(|w| {
                            IsWindowVisible(w).as_bool() && GetParent(w).ok() == Some(self.parent)
                        })))
        }
    }
    pub fn create(gpu: &Gpu, el: &EventLoopWindowTarget<()>, measure: bool) -> Result<Self> {
        unsafe {
            let prog =
                FindWindowW(w!("Progman"), None).context("Windows Explorer desktop unavailable")?;
            let def = |p| FindWindowExW(p, None, w!("SHELLDLL_DefView"), None);
            let raised =
                GetWindowLongW(prog, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0;
            let (parent, icons) = if raised {
                (prog, def(prog).context("No desktop icon host")?)
            } else {
                // Classic Explorer puts DefView above a separate WorkerW.
                let locate = || -> Option<(HWND, HWND)> {
                    let mut top = GetTopWindow(None).ok()?;
                    loop {
                        if let Ok(icons) = def(top) {
                            let host = FindWindowExW(None, top, w!("WorkerW"), None).ok()?;
                            if IsWindowVisible(host).as_bool() {
                                return Some((host, icons));
                            }
                        }
                        top = GetWindow(top, GW_HWNDNEXT).ok()?;
                    }
                };
                locate()
                    .or_else(|| {
                        SendMessageTimeoutW(
                            prog,
                            0x052c,
                            WPARAM(0xd),
                            LPARAM(1),
                            SMTO_ABORTIFHUNG,
                            750,
                            None,
                        );
                        locate()
                    })
                    .context("No safe wallpaper host. Start Windows Explorer and try again.")?
            };
            // On the raised desktop, Explorer itself paints over the wallpaper until it splits out WorkerW.
            let mut anchor = icons;
            let worker = if raised {
                if let Ok(other) = FindWindowExW(prog, None, w!("STATIC"), w!("Arc Wallpaper")) {
                    ensure!(
                        measure,
                        "Another version of Arc is active. Stop its wallpaper first."
                    );
                    anchor = other;
                }
                let locate = || {
                    FindWindowExW(prog, None, w!("WorkerW"), None)
                        .ok()
                        .filter(|h| IsWindowVisible(*h).as_bool())
                };
                if locate().is_none() {
                    ensure!(
                        !measure || anchor == icons,
                        "Cannot measure without an existing background host."
                    );
                    SendMessageTimeoutW(
                        prog,
                        0x052c,
                        WPARAM(0xd),
                        LPARAM(1),
                        SMTO_ABORTIFHUNG,
                        1000,
                        None,
                    );
                }
                Some(
                    locate()
                        .context("Waiting for Explorer's background window. Try Apply again.")?,
                )
            } else {
                None
            };
            let mut r = RECT::default();
            GetClientRect(parent, &mut r)?;
            let (width, height) = (r.right, r.bottom);
            let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            ensure!(
                width == GetSystemMetrics(SM_CXVIRTUALSCREEN)
                    && height == GetSystemMetrics(SM_CYVIRTUALSCREEN)
                    && width > 0
                    && height > 0,
                "Unexpected desktop size. Check your display layout."
            );
            ensure!(
                width <= gpu.device.limits().max_texture_dimension_2d as i32
                    && height <= gpu.device.limits().max_texture_dimension_2d as i32,
                "Desktop exceeds this GPU's surface limit."
            );
            let monitors = el
                .available_monitors()
                .map(|m| {
                    let p = m.position();
                    let s = m.size();
                    Rect::from_min_size(
                        pos2((p.x - x) as f32, (p.y - y) as f32),
                        vec2(s.width as f32, s.height as f32),
                    )
                })
                .collect::<Vec<_>>();
            ensure!(!monitors.is_empty(), "No monitors detected");
            let mut ex = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW;
            if raised {
                ex |= WS_EX_LAYERED;
            }
            let child = Child(
                CreateWindowExW(
                    ex,
                    w!("STATIC"),
                    w!("Arc Wallpaper"),
                    WS_CHILD | WS_CLIPSIBLINGS,
                    0,
                    0,
                    width,
                    height,
                    parent,
                    None,
                    None,
                    None,
                )
                .context("Create desktop window")?,
            );
            if raised {
                SetLayeredWindowAttributes(child.0, COLORREF(0), 255, LWA_ALPHA)
                    .context("Set desktop alpha")?;
            }
            let handle = Win32WindowHandle::new(NonZeroIsize::new(child.0 .0 as isize).unwrap());
            let surface =
                gpu.instance
                    .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                        raw_display_handle: RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
                        raw_window_handle: RawWindowHandle::Win32(handle),
                    })?;
            let target = gpu.target(surface, width as u32, height as u32)?;
            SetWindowPos(
                child.0,
                if raised { anchor } else { HWND_BOTTOM },
                0,
                0,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .context("Place wallpaper")?;
            let d = Self {
                target,
                monitors,
                child,
                parent,
                icons,
                raised,
                anchor,
                worker,
            };
            ensure!(d.valid(), "Could not place Arc beneath desktop icons.");
            Ok(d)
        }
    }
}
