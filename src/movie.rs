use crate::{gpu::Uploader, media::Shared};
use anyhow::{bail, Context, Result};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{IInspectable, Interface, HSTRING},
    Foundation::{TimeSpan, TypedEventHandler},
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::{Core::MediaSource, Playback::*},
    Storage::StorageFile,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::*, IDXGISurface},
        },
        System::WinRT::{
            Direct3D11::CreateDirect3D11SurfaceFromDXGISurface, RoInitialize, RoUninitialize,
            RO_INIT_MULTITHREADED,
        },
    },
};

struct Bridge {
    ctx: ID3D11DeviceContext,
    tex: ID3D11Texture2D,
    stage: ID3D11Texture2D,
    surface: IDirect3DSurface,
    size: [u32; 2],
}
impl Bridge {
    unsafe fn new(width: u32, height: u32) -> Result<Self> {
        let scale = (1920. / width as f64).min(1920. / height as f64).min(1.);
        let w = (width as f64 * scale).round().max(1.) as u32;
        let h = (height as f64 * scale).round().max(1.) as u32;
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
        let device = device.unwrap();
        let mut desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as _,
            ..Default::default()
        };
        let mut tex = None;
        device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        let surface =
            CreateDirect3D11SurfaceFromDXGISurface(&tex.cast::<IDXGISurface>()?)?.cast()?;
        desc.Usage = D3D11_USAGE_STAGING;
        desc.BindFlags = 0;
        desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as _;
        let mut stage = None;
        device.CreateTexture2D(&desc, None, Some(&mut stage))?;
        Ok(Self {
            ctx: ctx.unwrap(),
            tex,
            stage: stage.unwrap(),
            surface,
            size: [w, h],
        })
    }
    unsafe fn read(&self, p: &MediaPlayer, upload: &mut Uploader) -> Result<Arc<wgpu::Texture>> {
        p.CopyFrameToVideoSurface(&self.surface)?;
        self.ctx.CopyResource(&self.stage, &self.tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx
            .Map(&self.stage, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        // A mapped resource stays local to this decoder thread. Pass RowPitch
        // through directly and omit padding beyond the last accessible row.
        let len = m.RowPitch as usize * (self.size[1] as usize - 1) + self.size[0] as usize * 4;
        let pixels = std::slice::from_raw_parts(m.pData.cast::<u8>(), len);
        let frame = upload.write(self.size, true, pixels, m.RowPitch);
        self.ctx.Unmap(&self.stage, 0);
        Ok(frame)
    }
}
pub fn run(path: &Path, feed: &Shared, upload: &mut Uploader) -> Result<()> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = play(path, feed, upload);
    unsafe { RoUninitialize() };
    result
}
struct Player(MediaPlayer);
impl Drop for Player {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}
fn play(path: &Path, feed: &Shared, upload: &mut Uploader) -> Result<()> {
    let path = std::path::absolute(path)?;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.get()?;
    let source = MediaSource::CreateFromStorageFile(&file)?;
    let guard = Player(MediaPlayer::new()?);
    let p = &guard.0;
    p.CommandManager()?.SetIsEnabled(false)?;
    p.SetIsVideoFrameServerEnabled(true)?;
    p.SetIsLoopingEnabled(true)?;
    p.SetIsMuted(true)?;
    let dirty = Arc::new(AtomicBool::new(false));
    let flag = dirty.clone();
    let decoder = thread::current();
    p.VideoFrameAvailable(&TypedEventHandler::<MediaPlayer, IInspectable>::new(
        move |_, _| {
            flag.store(true, Ordering::Release);
            decoder.unpark();
            Ok(())
        },
    ))?;
    let err = feed.clone();
    p.MediaFailed(
        &TypedEventHandler::<MediaPlayer, MediaPlayerFailedEventArgs>::new(move |_, args| {
            let msg = args
                .as_ref()
                .and_then(|a| a.ErrorMessage().ok())
                .unwrap_or_default();
            err.lock().unwrap().error = Some(format!(
                "Windows could not play this file. Try H.264 MP4. {msg}"
            ));
            Ok(())
        }),
    )?;
    let session = p.PlaybackSession()?;
    p.SetSource(&source)?;
    p.Play()?;
    let start = Instant::now();
    let mut bridge = None;
    let mut prev = crate::media::Transport::default();
    loop {
        let (c, empty) = {
            let mut s = feed.lock().unwrap();
            if s.controls.stop || s.error.is_some() {
                break;
            }
            if s.frames == 0 && start.elapsed().as_secs() > 12 {
                bail!("No video frames. Try an H.264 MP4.")
            }
            if dirty.load(Ordering::Acquire) || s.controls.seek.is_some() {
                s.position = session.Position()?.Duration as f64 / 1e7;
                if s.duration <= 0. {
                    s.duration = session.NaturalDuration()?.Duration as f64 / 1e7;
                }
            }
            let c = s.controls;
            s.controls.seek = None;
            (c, s.frame.is_none())
        };
        if c.muted != prev.muted {
            p.SetIsMuted(c.muted)?
        }
        if c.playing != prev.playing {
            if c.playing {
                p.Play()?
            } else {
                p.Pause()?
            }
        }
        if let Some(t) = c.seek {
            session.SetPosition(TimeSpan {
                Duration: (t * 1e7) as i64,
            })?;
        }
        prev = c;
        if empty && dirty.swap(false, Ordering::AcqRel) {
            if bridge.is_none() {
                let (w, h) = (session.NaturalVideoWidth()?, session.NaturalVideoHeight()?);
                if w > 0 && h > 0 {
                    bridge = Some(unsafe { Bridge::new(w, h)? });
                }
            }
            if let Some(b) = &bridge {
                let frame = unsafe { b.read(p, upload) }.context("Reading movie frame")?;
                feed.lock().unwrap().publish(frame);
            }
        }
        thread::park_timeout(Duration::from_millis(if empty { 30 } else { 3 }));
    }
    Ok(())
}
