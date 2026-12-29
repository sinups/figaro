//! Draws the octopus with Metal: into the layer of a window, or into a picture to look at.

use super::paint::{self, Body, Paint, View};
use super::sim::Octopus;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::*;
use std::ptr::NonNull;

type Any<T> = Retained<ProtocolObject<T>>;

pub struct Painter {
    pub device: Any<dyn MTLDevice>,
    queue: Any<dyn MTLCommandQueue>,
    program: Any<dyn MTLComputePipelineState>,
}

/// Whether this Mac has what it is drawn with.
pub fn drawable() -> bool {
    static HAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *HAS.get_or_init(|| MTLCreateSystemDefaultDevice().is_some())
}

impl Painter {
    /// Err: this Mac cannot draw it, and the usual cursor stays.
    pub fn new() -> Result<Painter, String> {
        let device = MTLCreateSystemDefaultDevice().ok_or("no Metal device")?;
        let queue = device.newCommandQueue().ok_or("no command queue")?;
        let lib = device.newLibraryWithSource_options_error(&NSString::from_str(include_str!("octo.metal")), None).map_err(|e| e.localizedDescription().to_string())?;
        let draw = lib.newFunctionWithName(&NSString::from_str("draw")).ok_or("no program in the library")?;
        let program = device.newComputePipelineStateWithFunction_error(&draw).map_err(|e| e.localizedDescription().to_string())?;
        Ok(Painter { device, queue, program })
    }

    /// Puts the drawing into `to`; the caller shows it and commits.
    pub fn draw(&self, o: &Octopus, paint: &Paint, view: View, to: &ProtocolObject<dyn MTLTexture>) -> Option<Any<dyn MTLCommandBuffer>> {
        let (b, marks) = paint::scene(o, paint, view, to.width() as f32, to.height() as f32);
        let tiles = paint::tiles(&b, &marks);
        let buf = self.queue.commandBuffer()?;
        let enc = buf.computeCommandEncoder()?;
        enc.setComputePipelineState(&self.program);
        let group = 8;
        // SAFETY: each pointer is to a whole value of the length given, copied by the call:
        // `Body` and at most `paint::MARKS` of 48 bytes are under the 4096 `setBytes` takes. The
        // program reads a square for each 16 pixels of the picture, as many as `tiles` has, and
        // only the signs these name.
        unsafe {
            enc.setBytes_length_atIndex(NonNull::from(&b).cast(), size_of::<Body>(), 0);
            let lists = self.device.newBufferWithBytes_length_options(NonNull::new(tiles.as_ptr().cast_mut())?.cast(), size_of_val(&tiles[..]), MTLResourceOptions::StorageModeShared)?;
            enc.setBuffer_offset_atIndex(Some(&lists), 0, 1);
            if !marks.is_empty() {
                enc.setBytes_length_atIndex(NonNull::from(&marks[0]).cast(), size_of_val(&marks[..]), 2);
            }
            enc.setTexture_atIndex(Some(to), 0);
        }
        let groups = MTLSize { width: to.width().div_ceil(group), height: to.height().div_ceil(group), depth: 1 };
        enc.dispatchThreadgroups_threadsPerThreadgroup(groups, MTLSize { width: group, height: group, depth: 1 });
        enc.endEncoding();
        Some(buf)
    }

    /// A picture of the part `w` × `h` points: its size in pixels and the pixels, red first,
    /// multiplied by their opacity.
    pub fn picture(&self, o: &Octopus, paint: &Paint, view: View, w: f64, h: f64) -> Option<(usize, usize, Vec<u8>)> {
        let (w, h) = ((w * view.scale) as usize, (h * view.scale) as usize);
        // SAFETY: plain sizes, both above zero
        let d = unsafe { MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(MTLPixelFormat::BGRA8Unorm, w.max(1), h.max(1), false) };
        d.setUsage(MTLTextureUsage::ShaderWrite);
        d.setStorageMode(MTLStorageMode::Shared);
        let t = self.device.newTextureWithDescriptor(&d)?;
        let buf = self.draw(o, paint, view, &t)?;
        buf.commit();
        buf.waitUntilCompleted();
        let mut px = vec![0u8; w * h * 4];
        let all = MTLRegion { origin: MTLOrigin { x: 0, y: 0, z: 0 }, size: MTLSize { width: w, height: h, depth: 1 } };
        // SAFETY: `px` holds exactly `h` rows of `w` pixels
        unsafe { t.getBytes_bytesPerRow_fromRegion_mipmapLevel(NonNull::new(px.as_mut_ptr())?.cast(), w * 4, all, 0) };
        px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
        Some((w, h, px))
    }
}
