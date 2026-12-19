use anyhow::{ensure, Context, Result};
use egui::{
    epaint::{ClippedPrimitive, Mesh, Primitive},
    pos2, vec2, Color32, Rect, TextureId,
};
use egui_wgpu::{Renderer, ScreenDescriptor};
use std::sync::Arc;
use wgpu::*;
pub struct Target {
    pub surface: Surface<'static>,
    pub cfg: SurfaceConfiguration,
}
pub struct Gpu {
    pub instance: Instance,
    adapter: Adapter,
    pub device: Arc<Device>,
    queue: Arc<Queue>,
    pub painter: Renderer,
    format: TextureFormat,
}
pub struct Image {
    _texture: Arc<Texture>,
    pub id: TextureId,
    pub size: [u32; 2],
}
impl Gpu {
    pub async fn new(window: Arc<winit::window::Window>, photo: bool) -> Result<(Self, Target)> {
        let backends = if photo {
            [Backends::VULKAN, Backends::DX12]
        } else {
            [Backends::DX12, Backends::VULKAN]
        };
        for backend in backends {
            if let Ok(result) = Self::open(window.clone(), backend).await {
                return Ok(result);
            }
        }
        Self::open(window, Backends::all()).await
    }
    async fn open(
        window: Arc<winit::window::Window>,
        backends: Backends,
    ) -> Result<(Self, Target)> {
        let instance = Instance::new(InstanceDescriptor {
            backends,
            ..Default::default()
        });
        let size = window.inner_size();
        let surface = instance.create_surface(window)?;
        let adapter = instance
            .request_adapter(&RequestAdapterOptions {
                compatible_surface: Some(&surface),
                power_preference: PowerPreference::LowPower,
                force_fallback_adapter: false,
            })
            .await
            .context("A Vulkan or DX12 adapter is required")?;
        let (device, queue) = adapter
            .request_device(
                &DeviceDescriptor {
                    required_limits: Limits::default().using_resolution(adapter.limits()),
                    ..Default::default()
                },
                None,
            )
            .await?;
        let formats = surface.get_capabilities(&adapter).formats;
        let format = formats
            .iter()
            .find(|f| !f.is_srgb())
            .copied()
            .unwrap_or(formats[0]);
        let painter = Renderer::new(&device, format, None, 1);
        let gpu = Self {
            instance,
            adapter,
            device: Arc::new(device),
            queue: Arc::new(queue),
            painter,
            format,
        };
        let target = gpu.target(surface, size.width, size.height)?;
        Ok((gpu, target))
    }
    pub fn target(&self, surface: Surface<'static>, w: u32, h: u32) -> Result<Target> {
        ensure!(
            surface
                .get_capabilities(&self.adapter)
                .formats
                .contains(&self.format),
            "Desktop surface format unavailable"
        );
        let mut cfg = surface
            .get_default_config(&self.adapter, w.max(1), h.max(1))
            .context("GPU cannot present here")?;
        cfg.format = self.format;
        cfg.present_mode = PresentMode::AutoVsync;
        surface.configure(&self.device, &cfg);
        Ok(Target { surface, cfg })
    }
    pub fn uploader(&self) -> Uploader {
        Uploader {
            device: self.device.clone(),
            queue: self.queue.clone(),
            texture: None,
        }
    }
    pub fn flush(&self) {
        self.queue.submit([]);
    }
    pub fn attach(&mut self, slot: &mut Option<Image>, texture: Arc<Texture>) {
        if slot
            .as_ref()
            .is_some_and(|s| Arc::ptr_eq(&s._texture, &texture))
        {
            return;
        }
        self.release(slot);
        let id = self.painter.register_native_texture(
            &self.device,
            &texture.create_view(&Default::default()),
            FilterMode::Linear,
        );
        *slot = Some(Image {
            size: [texture.width(), texture.height()],
            _texture: texture,
            id,
        });
    }
    pub fn release(&mut self, slot: &mut Option<Image>) {
        if let Some(t) = slot.take() {
            self.painter.free_texture(&t.id)
        }
    }
    pub fn update(&mut self, d: &egui::TexturesDelta) {
        for (id, t) in &d.set {
            self.painter
                .update_texture(&self.device, &self.queue, *id, t);
        }
    }
    pub fn draw(&mut self, t: &Target, jobs: &[ClippedPrimitive], scale: f32) -> Result<()> {
        let frame = match t.surface.get_current_texture() {
            Ok(f) => f,
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                t.surface.configure(&self.device, &t.cfg);
                t.surface.get_current_texture()?
            }
            Err(e) => return Err(e.into()),
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let desc = ScreenDescriptor {
            size_in_pixels: [t.cfg.width, t.cfg.height],
            pixels_per_point: scale,
        };
        let cmds =
            self.painter
                .update_buffers(&self.device, &self.queue, &mut encoder, jobs, &desc);
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color::BLACK),
                        store: StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.painter.render(&mut pass, jobs, &desc);
        }
        self.queue
            .submit(cmds.into_iter().chain([encoder.finish()]));
        frame.present();
        Ok(())
    }
}
pub fn placement(area: Rect, size: [u32; 2], fill: bool) -> (Rect, Rect) {
    let ratio = size[0] as f32 / size[1] as f32;
    let k = ratio / area.aspect_ratio();
    if fill {
        let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2((1. / k).min(1.), k.min(1.)));
        (area, uv)
    } else {
        (
            Rect::from_center_size(
                area.center(),
                vec2(area.width() * k.min(1.), area.height() * (1. / k).min(1.)),
            ),
            Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
        )
    }
}
pub fn wallpaper(areas: &[Rect], img: &Image, fill: bool) -> Vec<ClippedPrimitive> {
    areas
        .iter()
        .map(|&area| {
            let (r, uv) = placement(area, img.size, fill);
            let mut mesh = Mesh::with_texture(img.id);
            mesh.add_rect_with_uv(r, uv, Color32::WHITE);
            ClippedPrimitive {
                clip_rect: area,
                primitive: Primitive::Mesh(mesh),
            }
        })
        .collect()
}
#[test]
fn crop_and_letterbox() {
    let area = Rect::from_min_size(pos2(0., 0.), vec2(200., 100.));
    assert_eq!(placement(area, [50, 50], false).0.width(), 100.);
    assert_eq!(placement(area, [50, 50], true).1.height(), 0.5);
}

// One worker owns each media texture. write_texture copies its input before returning,
// so D3D11 can unmap immediately and the GIF decoder can keep a single canvas.
pub struct Uploader {
    device: Arc<Device>,
    queue: Arc<Queue>,
    texture: Option<Arc<Texture>>,
}
impl Uploader {
    pub fn write(&mut self, size: [u32; 2], bgra: bool, bytes: &[u8], pitch: u32) -> Arc<Texture> {
        let [width, height] = size;
        let extent = Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.texture.get_or_insert_with(|| {
            Arc::new(self.device.create_texture(&TextureDescriptor {
                label: Some("Arc media"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: if bgra {
                    TextureFormat::Bgra8UnormSrgb
                } else {
                    TextureFormat::Rgba8UnormSrgb
                },
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            }))
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            bytes,
            ImageDataLayout {
                offset: 0,
                bytes_per_row: Some(pitch),
                rows_per_image: None,
            },
            extent,
        );
        texture.clone()
    }
}
