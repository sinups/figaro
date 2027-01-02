//! Draws the octopus on Windows with DirectX 12, into a picture: a window with soft edges takes
//! pictures. Without a graphics card the system's own software renderer does it.

use super::paint::{self, Body, Mark, Paint, View, MARKS};
use super::sim::Octopus;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// Where a picture of one size is drawn, and from where it is read.
struct Room {
    size: (u32, u32),
    texture: wgpu::Texture,
    read: wgpu::Buffer,
}

pub struct Painter {
    device: wgpu::Device,
    queue: wgpu::Queue,
    body: wgpu::RenderPipeline,
    signs: wgpu::RenderPipeline,
    numbers: [wgpu::Buffer; 2],
    groups: [wgpu::BindGroup; 2],
    room: Option<Room>,
}

/// The numbers as the shader reads them.
fn bytes<T: Copy>(all: &[T]) -> &[u8] {
    // SAFETY: `Body` and `Mark` are `f32`s and nothing else, with no gaps between them
    unsafe { std::slice::from_raw_parts(all.as_ptr().cast(), size_of_val(all)) }
}

impl Painter {
    /// Err: this computer cannot draw it, and the usual cursor stays.
    pub fn new() -> Result<Painter, String> {
        let mut d = wgpu::InstanceDescriptor::new_without_display_handle();
        d.backends = wgpu::Backends::DX12;
        let all = wgpu::Instance::new(d);
        let ask = |soft| pollster::block_on(all.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::LowPower, force_fallback_adapter: soft, ..Default::default() }));
        let card = ask(false).or_else(|_| ask(true)).map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(card.request_device(&Default::default())).map_err(|e| e.to_string())?;
        let code = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(include_str!("octo.wgsl").into()) });
        let pipe = |v: &str, f: &str, strip: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState { module: &code, entry_point: Some(v), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState { topology: if strip { wgpu::PrimitiveTopology::TriangleStrip } else { wgpu::PrimitiveTopology::TriangleList }, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &code,
                    entry_point: Some(f),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let (body, signs) = (pipe("body_v", "body_f", false), pipe("sign_v", "sign_f", true));
        let numbers = [size_of::<Body>(), MARKS * size_of::<Mark>()]
            .map(|n| device.create_buffer(&wgpu::BufferDescriptor { label: None, size: n as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
        let one = |k: usize| wgpu::BindGroupEntry { binding: k as u32, resource: numbers[k].as_entire_binding() };
        let group = |p: &wgpu::RenderPipeline, entries: &[wgpu::BindGroupEntry]| device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &p.get_bind_group_layout(0), entries });
        let groups = [group(&body, &[one(0)]), group(&signs, &[one(0), one(1)])];
        Ok(Painter { device, queue, body, signs, numbers, groups, room: None })
    }

    fn signs(&self, pass: &mut wgpu::RenderPass, some: std::ops::Range<usize>) {
        if !some.is_empty() {
            pass.set_pipeline(&self.signs);
            pass.set_bind_group(0, &self.groups[1], &[]);
            pass.draw(0..4, some.start as u32..some.end as u32);
        }
    }

    /// A picture of the part `w` × `h` points: its size in pixels and the pixels, red first,
    /// multiplied by their opacity. None: the graphics card is gone.
    pub fn picture(&mut self, o: &Octopus, paint: &Paint, view: View, w: f64, h: f64) -> Option<(usize, usize, Vec<u8>)> {
        let size = (((w * view.scale) as u32).max(1), ((h * view.scale) as u32).max(1));
        // rows are copied out at a step of 256 bytes
        let step = (size.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let whole = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
        if self.room.as_ref().is_none_or(|r| r.size != size) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: whole,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let read = self.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: u64::from(step * size.1), usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ, mapped_at_creation: false });
            self.room = Some(Room { size, texture, read });
        }
        let room = self.room.as_ref()?;
        let (b, marks) = paint::scene(o, paint, view, size.0 as f32, size.1 as f32);
        self.queue.write_buffer(&self.numbers[0], 0, bytes(&[b]));
        if !marks.is_empty() {
            self.queue.write_buffer(&self.numbers[1], 0, bytes(&marks));
        }
        let to = room.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &to, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
                ..Default::default()
            });
            let behind = paint::behind(&marks);
            self.signs(&mut pass, 0..behind);
            let [x, y, w, h] = paint::bounds(&b);
            if w > 0 && h > 0 {
                pass.set_scissor_rect(x, y, w, h);
                pass.set_pipeline(&self.body);
                pass.set_bind_group(0, &self.groups[0], &[]);
                pass.draw(0..3, 0..1);
                pass.set_scissor_rect(0, 0, size.0, size.1);
            }
            self.signs(&mut pass, behind..marks.len());
        }
        enc.copy_texture_to_buffer(room.texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: &room.read, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(step), rows_per_image: None } }, whole);
        self.queue.submit([enc.finish()]);
        room.read.map_async(wgpu::MapMode::Read, .., |_| {});
        self.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mut px = Vec::with_capacity((size.0 * size.1 * 4) as usize);
        {
            let all = room.read.get_mapped_range(..).ok()?;
            all.chunks_exact(step as usize).for_each(|row| px.extend_from_slice(&row[..size.0 as usize * 4]));
        }
        room.read.unmap();
        Some((size.0 as usize, size.1 as usize, px))
    }
}
