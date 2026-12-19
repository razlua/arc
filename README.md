<img src="assets/Arc.png" width="96" alt="ARC">

# Arc - Fast & Lightweight Wallpapers

Turn photos, GIFs and videos into live Windows wallpapers. Built with Rust and wgpu, Arc supports multiple monitors, tray controls and optional auto-start on signin.

## Quick start

Double-click **Arc.exe**. The built-in Afterglow animation opens as a preview. Nothing changes on your desktop until you choose **Apply wallpaper**.

1. Drop one local file on Arc, use **Open file** (Ctrl+O) or drag a file onto Arc.exe in Explorer.
2. Choose **Fill** to crop the edges or **Fit** to keep the whole image with black bars. The preview uses the primary displays proportions.
3. Click **Apply wallpaper** or press Enter. Arc repeats the same media independently sized on each connected display, below the desktop icons. Minimize Arc to leave it running.
4. **Stop** or Esc removes the wallpaper. Closing Arc exits by default. Ctrl+Q always exits and restores your desktop.

**Space** toggles pause. Click or drag the timeline to seek. GIFs and videos loop. Videos start muted. **Unmute** enables the Windows audio track. Opening a new file previews it while the previous wallpaper keeps running. Apply replaces it. Stop removes the current desktop wallpaper even while previewing another file. **Demo** returns to the included scene.

## Tray and sign-in

**Settings** is in the top bar. Both options start off.

- **Start Arc at Windows sign-in** launches this copy of Arc in the tray for your Windows account. Apply a wallpaper once first. Arc remembers the last applied file (or Demo), Fit/Fill and sound setting. Playback restarts from the beginning. An unmuted movie will resume with sound. Stop affects this session only. Untick the startup option to disable future automatic launches.
- **Close to system tray** makes the X button hide Arc. **Ctrl+H** and **Settings → Hide in tray** hide it anytime. A hidden preview does no drawing.
- Click the Arc icon by the clock to reopen. Check the hidden-icons arrow if necessary. Right-click for Show Arc, Hide in tray, Pause/Resume, Stop wallpaper or Exit Arc. Pause controls the applied media even when previewing another file. Ctrl+Q exits from the main window.
- At sign-in, a missing or unsupported file leaves your desktop alone. Open the tray icon to see the issue, then choose a new file and Apply. With no saved wallpaper, Arc waits in the tray.
- Preferences are local to the current user under HKCU\Software\ArcLiveWallpaper. Enabling startup adds ArcLiveWallpaper under HKCU\Software\Microsoft\Windows\CurrentVersion\Run. The value points to the exact executable with the --startup flag. Turn it off before moving or renaming the executable, then enable it from the new location. Launching another copy of this version reopens the existing one.

## Media

- PNG, JPEG, BMP, TIFF and static WebP. Up to 8192 pixels per side and 40 megapixels. Transparent regions appear against black.
- Animated GIF up to 12 megapixels. Arc indexes frame delays, then decodes sequentially. Backward seeking in a long GIF may take time.
- Local movies via Windows Media Player APIs. H.264 MP4 is the recommended format. MOV, M4V, MKV, AVI, WMV, WebM, MPEG and TS depend on installed Windows codecs. No external FFmpeg needed. DRM, streaming URLs, subtitles and track selection are unsupported. Windows N needs the Media Feature Pack.
- Video uses a Direct3D 11 frame surface capped at 1920 pixels on the longer side, with a CPU staging copy to wgpu. The decoder writes mapped rows directly into the wgpu upload, avoiding a second CPU frame buffer. Only one decoded frame waits for the renderer. Movie length does not determine frame buffer size. High frame rates, large desktops and previewing two movies may increase load. There is no automatic fullscreen-game pause.

## Graphics and performance

Both DirectX 12 and Vulkan ship in Arc. Normal launch and opening or restoring a movie try DX12 first. Opening a picture or GIF directly, or restoring either at sign-in, tries Vulkan first. The built-in demo uses DX12 on normal launch and prefers Vulkan when restored at sign-in. If the preferred backend cannot initialize, Arc tries the other and then automatic wgpu discovery. Switching media keeps the initialized renderer. The movie decoder uses Windows Direct3D 11 independently of the presentation backend.

Hiding the preview releases its presentation surface. Arc recreates it when shown. Animated media wakes the renderer when a frame is available. See BENCHMARKS.md for local measurements and limits.

## Desktop and build

Designed for Windows 11 x64 with Explorer and a Vulkan or DX12 GPU. Explorer's desktop host is undocumented and can change. Arc checks the icon host and uses a temporary child window. If Explorer restarts or your display setup changes, stop and reapply or relaunch Arc. Avoid running multiple wallpaper apps at the same time. The older WorkerW layout is included but untested.

The executable contains the demo. To rebuild from this folder use stable Rust x86_64-pc-windows-msvc, Visual Studio C++ Build Tools and a Windows SDK with rc.exe and mt.exe on PATH. In an x64 Developer PowerShell run:

~~~powershell
cargo test --locked --release
cargo build --locked --release
.\target\release\Arc.exe
~~~

Before sharing a Windows build, run **.\tools\privacy-build.ps1** from the project root. It remaps build paths for Rust and its dependencies, runs the release tests and checks the executable for Windows user profile paths. Publish only the checked executable. Keep debug symbols and the rest of the build directory private.

The Windows compatibility manifest is needed for layered child windows. The Rust modules separate playback (media and movie), GPU upload and presentation (gpu), Explorer integration (desktop), interface (ui) and lifecycle (app).


