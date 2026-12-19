use anyhow::{ensure, Result};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::OsString,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::PathBuf,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        System::{
            DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW, Threading::CreateMutexW,
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
};
const NOTICE: u32 = WM_APP + 10;
const REOPEN: u32 = WM_APP + 11;
const CLASS: *const u16 = w!("ArcLiveWallpaperController02");
#[derive(Debug)]
pub enum Event {
    Show,
    Hide,
    Open(PathBuf),
    Toggle,
    Stop,
    Quit,
    Menu,
    Restart,
}
thread_local! {
    static QUEUE:RefCell<VecDeque<Event>>=RefCell::new(VecDeque::new());
    static TASKBAR:Cell<u32>=const{Cell::new(0)};
}
pub fn next() -> Option<Event> {
    QUEUE.with(|q| q.borrow_mut().pop_front())
}
fn post(e: Event) {
    QUEUE.with(|q| q.borrow_mut().push_back(e));
}
unsafe extern "system" fn proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        NOTICE => match lp as u32 {
            WM_LBUTTONUP => post(Event::Show),
            WM_RBUTTONUP | WM_CONTEXTMENU => post(Event::Menu),
            _ => {}
        },
        REOPEN => post(Event::Show),
        WM_COPYDATA if lp != 0 => {
            let d = &*(lp as *const COPYDATASTRUCT);
            if d.dwData == 42
                && d.cbData > 0
                && d.cbData <= 65536
                && d.cbData % 2 == 0
                && !d.lpData.is_null()
            {
                let words =
                    std::slice::from_raw_parts(d.lpData as *const u16, d.cbData as usize / 2);
                let path = PathBuf::from(OsString::from_wide(words));
                if path.is_absolute() {
                    post(Event::Open(path));
                    return 1;
                }
            }
        }
        WM_COMMAND => match wp & 65535 {
            1 => post(Event::Show),
            5 => post(Event::Hide),
            2 => post(Event::Toggle),
            3 => post(Event::Stop),
            4 => post(Event::Quit),
            _ => {}
        },
        x if x != 0 && x == TASKBAR.with(Cell::get) => post(Event::Restart),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    0
}
pub struct Tray {
    h: HWND,
    icon: HICON,
    lock: HANDLE,
    pub ready: bool,
}
impl Tray {
    pub fn start(startup: bool, path: Option<&std::path::Path>) -> Result<Option<Self>> {
        unsafe {
            let lock = CreateMutexW(
                std::ptr::null(),
                0,
                w!("Local\\ArcLiveWallpaperController02"),
            );
            ensure!(lock != 0, "Windows could not create Arc's instance lock.");
            if GetLastError() == ERROR_ALREADY_EXISTS {
                CloseHandle(lock);
                if !startup {
                    for _ in 0..30 {
                        let h = FindWindowW(CLASS, std::ptr::null());
                        if h != 0 {
                            if let Some(p) = path {
                                let mut words: Vec<u16> = p.as_os_str().encode_wide().collect();
                                let copy = COPYDATASTRUCT {
                                    dwData: 42,
                                    cbData: (words.len() * 2) as u32,
                                    lpData: words.as_mut_ptr().cast(),
                                };
                                SendMessageTimeoutW(
                                    h,
                                    WM_COPYDATA,
                                    0,
                                    &copy as *const _ as isize,
                                    SMTO_ABORTIFHUNG,
                                    1000,
                                    std::ptr::null_mut(),
                                );
                            }
                            PostMessageW(h, REOPEN, 0, 0);
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                }
                return Ok(None);
            }
            TASKBAR.with(|m| m.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: CLASS,
                ..std::mem::zeroed()
            };
            ensure!(
                RegisterClassW(&class) != 0,
                "Cannot register tray controller."
            );
            let h = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                w!("Arc Live Wallpaper"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                0,
                0,
                instance,
                std::ptr::null(),
            );
            ensure!(h != 0, "Cannot create tray controller.");
            let icon = LoadImageW(
                instance,
                101usize as *const u16,
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            );
            let mut t = Self {
                h,
                icon,
                lock,
                ready: false,
            };
            t.install();
            Ok(Some(t))
        }
    }
    fn data(&self) -> NOTIFYICONDATAW {
        let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        n.cbSize = std::mem::size_of_val(&n) as u32;
        n.hWnd = self.h;
        n.uID = 1;
        n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        n.uCallbackMessage = NOTICE;
        n.hIcon = self.icon;
        for (z, a) in n
            .szTip
            .iter_mut()
            .zip("Arc · Live wallpaper".encode_utf16())
        {
            *z = a
        }
        n
    }
    pub fn install(&mut self) {
        unsafe {
            let n = self.data();
            self.ready = self.icon != 0
                && (Shell_NotifyIconW(NIM_ADD, &n) != 0 || Shell_NotifyIconW(NIM_MODIFY, &n) != 0);
        }
    }
    pub fn menu(&self, active: bool, playing: bool, animated: bool) {
        unsafe {
            let menu = CreatePopupMenu();
            if menu == 0 {
                return;
            }
            let mut point = POINT { x: 0, y: 0 };
            GetCursorPos(&mut point);
            AppendMenuW(menu, MF_STRING, 1, w!("Show Arc"));
            AppendMenuW(menu, MF_STRING, 5, w!("Hide in tray"));
            AppendMenuW(
                menu,
                if animated { MF_STRING } else { MF_GRAYED },
                2,
                if playing { w!("Pause") } else { w!("Resume") },
            );
            AppendMenuW(
                menu,
                if active { MF_STRING } else { MF_GRAYED },
                3,
                w!("Stop wallpaper"),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            AppendMenuW(menu, MF_STRING, 4, w!("Exit Arc"));
            SetForegroundWindow(self.h);
            let id = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.h,
                std::ptr::null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.h, WM_NULL, 0, 0);
            if id != 0 {
                PostMessageW(self.h, WM_COMMAND, id as usize, 0);
            }
        }
    }
    pub fn metrics(&self, frames: usize, preview: usize) {
        unsafe {
            SetPropW(self.h, w!("ArcDesktopFrames"), frames as isize);
            SetPropW(self.h, w!("ArcPreviewFrames"), preview as isize);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyWindow(self.h);
            DestroyIcon(self.icon);
            CloseHandle(self.lock);
        }
    }
}
