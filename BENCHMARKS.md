# Arc 0.3 · Matched Windows benchmarks

**Tray memory fell by 30 MiB for MP4, 40 MiB for GIF and 37 MiB for PNG.** The 30 fps movie submitted 448 frames in 15 seconds in both tray runs. Arc still uses the same resolution, source timing, linear filtering and Fit/Fill rules.

## Arc 0.2 → Arc 0.3

Each pair shows the freshly rerun 0.2 release on the left and the optimized build on the right. RAM is the process working set in MiB. All percentages are averages.

| Wallpaper | CPU | RAM mean | RAM peak sampled | GPU 3D | GPU decode | Wallpaper draws in 15 s |
|---|---:|---:|---:|---:|---:|---:|
| MP4, open | 1.74 → 1.55% | 314.5 → 275.0 | 325.8 → 277.0 | 4.86 → 4.35% | 5.34 → 5.04% | 449 → 450 |
| MP4, tray | 1.44 → 1.35% | 312.2 → 282.6 | 319.7 → 295.0 | 4.47 → 3.73% | 5.18 → 4.94% | 448 → 448 |
| GIF, tray | 0.99 → 0.35% | 175.8 → 136.0 | 180.5 → 137.5 | 0.744 → 0.747% | 0 → 0% | 188 → 188 |
| PNG, tray | 0.00 → 0.01% | 162.2 → 125.4 | 162.2 → 125.4 | 0 → 0% | 0 → 0% | 0 → 0 |

- The still drew once before sampling. The small increase in still CPU and GIF 3D use is within the variability of a short run. Preview draws stayed at zero in the tray. The MP4 tray interval included a loop and retained more memory than the open interval in 0.3. Hiding the window alone does not guarantee a lower working set.
- One-second submission counts were 29–31 → 30 for open video, 28–30 → 28–30 for hidden video and 12–13 → 12–13 for GIF. These are app submissions. Actual display scanout, frame-time percentiles, VRAM and power were not measured.
- One sample per build and case after a 3 s warm-up, 15 s measured. The GIF case was repeated after adding a limit on pending GIF uploads during file dialogs. The table uses that final run. The first 0.3 GIF run gave 0.37% CPU, 135.9 MiB and 187 draws. Other workloads were unchanged.

## Method and coverage

Both releases used the same Windows machine, synthetic clip, display layout and test sequence with Fill and muted audio. Hardware identifiers are omitted. Other apps could cover the desktop. CPU is kernel plus user time from GetProcessTimes divided by elapsed time and the number of logical processors. GetProcessMemoryInfo and per-process Windows PDH GPU Engine counters were sampled once a second. Each GPU column averages the busiest engine in that category per sample. GPU categories overlap. No other wallpaper app was benchmarked.

Arc initializes a preferred backend first. Movies and normal launch prefer DX12. Direct picture and GIF launches and image restores prefer Vulkan. The other backend is a fallback. Changing files reuses the renderer. The movie decoder uploads mapped rows without a second full CPU frame copy. GIFs reuse a canvas and composite frame rectangles. Hiding the preview releases its presentation surface.

Six release tests passed, including comparing all 48 original GIF frames pixel for pixel with the previous decoder. Live checks covered both backends, moving movie and GIF surfaces, pause/resume, tray hide and repeated reopen, missing media, duplicate startup, changing from still to video, Stop and Exit. Sign-in registration was tested on a disposable non-startup key. No Windows sign-out or forced driver failure test was performed.


## Reproduce

Exit Arc first. From this folder, use FFmpeg and Python 3 for this optional check. Arc itself requires neither. The MP4 is a 30-second H.264 testsrc2 clip at 1920 × 1080, 30 fps. The embedded GIF is 1280 × 720, 48 frames at 80 ms. The original still was a 1280 × 720 PNG of the same scene before GIF quantization. The command below uses the GIF's first frame as a close substitute.

~~~powershell
ffmpeg -f lavfi -i "testsrc2=s=1920x1080:r=30:duration=30" -c:v libx264 -preset veryfast -crf 20 -threads 4 bench.mp4
ffmpeg -i assets/Afterglow.gif -frames:v 1 test.png
python tools/benchmark.py
~~~

This temporarily displays test wallpapers. The harness launches Arc with --measure, bypasses saved settings and startup registration, controls only its test processes, and removes the test surfaces on exit. The tray-only launches use --startup with an isolated media selection. Pausing and resuming, duplicate startup, Stop and Exit are also exercised.
