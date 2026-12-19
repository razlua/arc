use anyhow::{bail, ensure, Context, Result};
use image::ImageReader;
use std::{
    fs::File,
    io::{BufReader, Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub type Shared = Arc<Mutex<Feed>>;
use crate::gpu::Uploader;
type Pixels = Arc<wgpu::Texture>;
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Picture,
    Gif,
    Movie,
}
#[derive(Clone, Copy)]
pub struct Transport {
    pub playing: bool,
    pub repeat: bool,
    pub rate: f64,
    pub muted: bool,
    pub seek: Option<f64>,
    pub stop: bool,
}
impl Default for Transport {
    fn default() -> Self {
        Self {
            playing: true,
            repeat: true,
            rate: 1.,
            muted: true,
            seek: None,
            stop: false,
        }
    }
}
#[derive(Default)]
pub struct Feed {
    pub wake: Option<winit::event_loop::EventLoopProxy<()>>,
    pub frame: Option<Pixels>,
    pub controls: Transport,
    pub position: f64,
    pub duration: f64,
    pub error: Option<String>,
    pub frames: u64,
    pub ended: bool,
}
impl Feed {
    pub fn publish(&mut self, frame: Pixels) {
        self.frame = Some(frame);
        self.frames += 1;
        if let Some(w) = &self.wake {
            let _ = w.send_event(());
        }
    }
    pub fn toggle(&mut self) {
        if self.ended {
            self.controls.seek = Some(0.);
            self.ended = false;
        }
        self.controls.playing = !self.controls.playing;
    }
    pub fn jump(&mut self, t: f64) {
        self.controls.seek = Some(t.clamp(0., self.duration));
        self.ended = false;
    }
}
pub struct Media {
    pub name: String,
    pub kind: Kind,
    pub feed: Shared,
}
impl Drop for Media {
    fn drop(&mut self) {
        self.feed.lock().unwrap().controls.stop = true;
    }
}
pub const EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "gif", "mp4", "m4v", "mov", "mkv", "avi",
    "wmv", "webm", "mpg", "mpeg", "ts", "m2ts",
];
impl Media {
    pub fn open(
        path: Option<PathBuf>,
        mut upload: Uploader,
        wake: winit::event_loop::EventLoopProxy<()>,
    ) -> Result<Self> {
        let name = path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or("Afterglow.gif".into());
        let ext = name.rsplit('.').next().unwrap().to_lowercase();
        ensure!(
            EXTENSIONS.contains(&ext.as_str()),
            "Choose a picture, GIF or video file."
        );
        let kind = match ext.as_str() {
            "gif" => Kind::Gif,
            "png" | "jpg" | "jpeg" | "bmp" | "webp" | "tif" | "tiff" => Kind::Picture,
            _ => Kind::Movie,
        };
        let feed = Shared::default();

        feed.lock().unwrap().wake = Some(wake);
        let worker = feed.clone();
        thread::Builder::new()
            .name("Arc media".into())
            .spawn(move || {
                let result =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match kind {
                        Kind::Gif => gif_stream(path.as_deref(), &worker, &mut upload),
                        Kind::Picture => picture(path.as_ref().unwrap(), &worker, &mut upload),
                        Kind::Movie => {
                            crate::movie::run(path.as_ref().unwrap(), &worker, &mut upload)
                        }
                    }))
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Could not decode this file.")));
                if let Err(e) = result {
                    worker.lock().unwrap().error = Some(format!("{e:#}"));
                }
            })?;
        Ok(Self { name, kind, feed })
    }
}
fn dimensions(w: u32, h: u32) -> Result<()> {
    ensure!(
        w > 0 && h > 0 && w <= 8192 && h <= 8192 && u64::from(w) * u64::from(h) <= 40_000_000,
        "Image exceeds 8192 px per side or 40 megapixels."
    );
    Ok(())
}
fn picture(path: &Path, feed: &Shared, upload: &mut Uploader) -> Result<()> {
    let (w, h) = ImageReader::open(path)?
        .with_guessed_format()?
        .into_dimensions()?;
    dimensions(w, h)?;
    let mut decoder = ImageReader::open(path)?
        .with_guessed_format()?
        .into_decoder()?;
    use image::ImageDecoder;
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let mut im = img.into_rgba8();
    for px in im.pixels_mut() {
        let a = px[3] as u16;
        if a != 255 {
            for c in &mut px.0[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8;
            }
        }
    }
    let frame = upload.write([im.width(), im.height()], false, &im, im.width() * 4);
    feed.lock().unwrap().publish(frame);
    Ok(())
}

trait ReadSeek: Read + std::io::Seek {}
impl<T: Read + std::io::Seek> ReadSeek for T {}
fn gif_reader(file: Option<&Path>) -> Result<BufReader<Box<dyn ReadSeek>>> {
    let source: Box<dyn ReadSeek> = if let Some(p) = file {
        Box::new(File::open(p)?)
    } else {
        Box::new(Cursor::new(
            include_bytes!("../assets/Afterglow.gif").as_slice(),
        ))
    };
    Ok(BufReader::new(source))
}

// Composite only the changed rectangle. A previous frame can request clearing
// or restoring its own rectangle before the next one is drawn.
struct Canvas {
    pixels: Vec<u8>,
    undo: Vec<u8>,
    stride: usize,
    previous: Option<(usize, usize, usize, gif::DisposalMethod)>,
}
impl Canvas {
    fn new(w: u32, h: u32) -> Self {
        Self {
            pixels: vec![0; (w * h * 4) as usize],
            undo: Vec::new(),
            stride: w as usize * 4,
            previous: None,
        }
    }
    fn reset(&mut self) {
        self.previous = None;
        self.pixels.fill(0);
    }
    fn draw(&mut self, frame: &gif::Frame<'_>, global: Option<&[u8]>) -> Result<()> {
        use gif::DisposalMethod::{Background, Previous};
        if let Some((origin, width, rows, method)) = self.previous.take() {
            for j in 0..rows {
                let start = origin + self.stride * j;
                let dst = &mut self.pixels[start..start + width];
                match method {
                    Background => dst.fill(0),
                    Previous => dst.copy_from_slice(&self.undo[j * width..(j + 1) * width]),
                    _ => break,
                }
            }
        }
        let x = frame.left as usize * 4;
        let y = frame.top as usize;
        let width = (frame.width as usize * 4).min(self.stride.saturating_sub(x));
        let height =
            (frame.height as usize).min((self.pixels.len() / self.stride).saturating_sub(y));
        if width == 0 || height == 0 {
            return Ok(());
        }
        let origin = y * self.stride + x;
        let palette = frame
            .palette
            .as_deref()
            .or(global)
            .context("GIF missing palette")?;
        let mut table = [[0u8; 4]; 256];
        for (color, rgb) in table.iter_mut().zip(palette.chunks_exact(3)) {
            *color = [rgb[0], rgb[1], rgb[2], 255];
        }
        self.undo.clear();
        for (j, src) in frame
            .buffer
            .chunks_exact(frame.width as usize)
            .take(height)
            .enumerate()
        {
            let start = origin + j * self.stride;
            let row = &mut self.pixels[start..start + width];
            if frame.dispose == Previous {
                self.undo.extend_from_slice(row);
            }
            for (dst, &idx) in row.chunks_exact_mut(4).zip(src) {
                if Some(idx) != frame.transparent {
                    dst.copy_from_slice(&table[idx as usize]);
                }
            }
        }
        self.previous = Some((origin, width, height, frame.dispose));
        Ok(())
    }
}
fn gif_frames(file: Option<&Path>) -> Result<gif::Decoder<BufReader<Box<dyn ReadSeek>>>> {
    Ok(gif::DecodeOptions::new().read_info(gif_reader(file)?)?)
}
fn gif_stream(path: Option<&Path>, feed: &Shared, upload: &mut Uploader) -> Result<()> {
    // Index compressed frame delays only. The compositing decoder runs sequentially.
    let mut options = gif::DecodeOptions::new();
    options.skip_frame_decoding(true);
    let mut reader = options.read_info(gif_reader(path)?)?;
    let (w, h) = (reader.width() as u32, reader.height() as u32);
    dimensions(w, h)?;
    ensure!(w * h <= 12_000_000, "GIF exceeds 12 megapixels.");
    let mut ends = Vec::new();
    let mut duration = 0.;
    while let Some(frame) = reader.read_next_frame()? {
        if feed.lock().unwrap().controls.stop {
            return Ok(());
        }
        duration += if frame.delay < 2 {
            0.1
        } else {
            frame.delay as f64 / 100.
        };
        ends.push(duration);
        if ends.len() > 1_000_000 {
            bail!("Too many GIF frames.")
        }
    }
    ensure!(!ends.is_empty(), "GIF has no frames.");
    drop(reader);
    feed.lock().unwrap().duration = duration;
    let mut frames = gif_frames(path)?;
    let global = frames.global_palette().map(<[u8]>::to_vec);
    let mut canvas = Canvas::new(w, h);
    let mut current = None;
    let mut next = 0;
    let mut previous = Instant::now();
    loop {
        let now = Instant::now();
        let delta = now.duration_since(previous).as_secs_f64();
        previous = now;
        let target = {
            let mut s = feed.lock().unwrap();
            let c = s.controls;
            if c.stop {
                return Ok(());
            }
            if let Some(t) = s.controls.seek.take() {
                s.position = t;
            } else if c.playing {
                s.position += delta * c.rate;
                if s.position >= duration {
                    if c.repeat {
                        s.position %= duration;
                    } else {
                        s.position = duration;
                        s.ended = true;
                        s.controls.playing = false;
                    }
                }
            }
            ends.partition_point(|&x| x <= s.position)
                .min(ends.len() - 1)
        };
        // Keep at most one GIF upload waiting while the UI is busy (for example during a file dialog).
        if current != Some(target) && feed.lock().unwrap().frame.is_none() {
            if target < next {
                frames = gif_frames(path)?;
                canvas.reset();
                next = 0;
            }
            while next <= target {
                let frame = frames.read_next_frame()?.context("Incomplete GIF")?;
                canvas.draw(frame, global.as_deref())?;
                let mut s = feed.lock().unwrap();
                if s.controls.stop {
                    return Ok(());
                }
                if next == target {
                    drop(s);
                    let frame = upload.write([w, h], false, &canvas.pixels, w * 4);
                    s = feed.lock().unwrap();
                    s.publish(frame);
                    current = Some(next);
                }
                next += 1;
                if s.controls.seek.is_some() {
                    break;
                }
            }
        }
        let until_next = {
            let s = feed.lock().unwrap();
            if s.controls.seek.is_some() {
                0.
            } else if !s.controls.playing {
                0.03
            } else {
                ((ends[target] - s.position) / s.controls.rate - now.elapsed().as_secs_f64())
                    .clamp(0.001, 0.025)
            }
        };
        thread::sleep(Duration::from_secs_f64(until_next));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gif_matches_reference() {
        use image::AnimationDecoder;
        let mut decoder = gif_frames(None).unwrap();
        let global = decoder.global_palette().map(<[u8]>::to_vec);
        let mut canvas = Canvas::new(decoder.width() as u32, decoder.height() as u32);
        let reference = image::codecs::gif::GifDecoder::new(gif_reader(None).unwrap()).unwrap();
        let mut count = 0;
        for expected in reference.into_frames() {
            let frame = decoder.read_next_frame().unwrap().unwrap();
            canvas.draw(frame, global.as_deref()).unwrap();
            assert!(
                canvas.pixels == *expected.unwrap().buffer().as_raw(),
                "GIF differs on frame {count}"
            );
            count += 1;
        }
        assert_eq!(count, 48);
    }
    #[test]
    fn gif_disposal_and_transparency() {
        use gif::DisposalMethod::*;
        let pal = [11, 22, 33, 44, 55, 66];
        let mut c = Canvas::new(2, 1);
        let mut f = gif::Frame {
            width: 2,
            height: 1,
            buffer: vec![0, 0].into(),
            dispose: Keep,
            ..Default::default()
        };
        c.draw(&f, Some(&pal)).unwrap();
        f.width = 1;
        f.left = 1;
        f.buffer = vec![1].into();
        f.dispose = Previous;
        c.draw(&f, Some(&pal)).unwrap();
        assert_eq!(c.pixels[4], 44);
        f.left = 0;
        f.dispose = Background;
        c.draw(&f, Some(&pal)).unwrap();
        assert_eq!(c.pixels, [44, 55, 66, 255, 11, 22, 33, 255]);
        f.left = 1;
        f.transparent = Some(1);
        c.draw(&f, Some(&pal)).unwrap();
        assert_eq!(c.pixels, [0, 0, 0, 0, 11, 22, 33, 255]);
    }
    #[test]
    fn bounds() {
        assert!(dimensions(8192, 8192).is_err());
        assert!(dimensions(3840, 2160).is_ok());
    }
    #[test]
    fn seek_and_restart() {
        let mut f = Feed::default();
        f.duration = 10.;
        f.jump(44.);
        assert_eq!(f.controls.seek, Some(10.));
        f.controls.playing = false;
        f.ended = true;
        f.toggle();
        assert_eq!(f.controls.seek, Some(0.));
        assert!(f.controls.playing);
    }
}
