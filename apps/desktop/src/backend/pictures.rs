//! How pictures reach Rune's surface. The decoder writes each one shown on
//! macOS straight into a CoreVideo buffer that the GPU reads without a
//! copy, from a pool that takes it back once Rune lets it go; elsewhere
//! into the bytes Rune uploads.

use mana_core::playback::ffmpeg::decoder::{Decoder, Picture};
use rune::NativeSurface;
use rune::native_surface::{ColorGamut, ColorInfo, Matrix, Transfer};

/// Broadcast video: limited range, BT.709 above standard definition, on
/// BT.709's primaries, which are sRGB's.
fn color(picture: Picture) -> ColorInfo {
    let matrix = if picture.height <= 576 { Matrix::Bt601 } else { Matrix::Bt709 };
    ColorInfo { matrix, transfer: Transfer::Bt709, gamut: ColorGamut::Srgb }
}

#[cfg(target_os = "macos")]
pub use macos::Pictures;

#[cfg(not(target_os = "macos"))]
pub use bytes::Pictures;

#[cfg(target_os = "macos")]
mod macos {
    use std::ptr::{NonNull, null_mut};

    use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_core_video::*;
    use rune::native_surface::macos::PixelBuffer;

    use super::*;

    #[derive(Default)]
    pub struct Pictures {
        pool: Pool,
    }

    impl Pictures {
        /// Writes `picture`, held by `decoder`, and hands it to `surface`
        /// as picture `id`.
        pub fn show(&mut self, decoder: &mut Decoder, picture: Picture, surface: &NativeSurface, id: u64) -> Result<(), String> {
            let buffer = self.pool.buffer(picture)?;
            write(&buffer, decoder, picture)?;
            set_color(&buffer, color(picture));
            // SAFETY: the buffer is written and stays untouched until the
            // pool gets it back, after Rune's last use.
            let pixels = unsafe { PixelBuffer::from_raw(CFRetained::as_ptr(&buffer).as_ptr().cast()) }?;
            surface.push(pixels, id)
        }
    }

    /// The buffers of the pictures' size. CoreVideo keeps the buffers it
    /// gets back for a second, then frees them: it holds the few in flight.
    #[derive(Default)]
    pub(super) struct Pool(Option<((u32, u32), CFRetained<CVPixelBufferPool>)>);

    // SAFETY: the pool moves to the video thread and is used by it alone;
    // CoreFoundation retain and release are thread-safe.
    unsafe impl Send for Pool {}

    impl Pool {
        /// A free buffer of the picture's size, from a new pool if the size
        /// changed.
        pub(super) fn buffer(&mut self, picture: Picture) -> Result<CFRetained<CVPixelBuffer>, String> {
            let size = (picture.width, picture.height);
            if self.0.as_ref().is_none_or(|(made, _)| *made != size) {
                self.0 = Some((size, pool(size)?));
            }
            let (_, pool) = self.0.as_ref().expect("made above");
            let mut raw = null_mut();
            // SAFETY: `pool` is live and `raw` a valid out-pointer.
            check(unsafe { CVPixelBufferPool::create_pixel_buffer(None, pool, NonNull::from(&mut raw)) }, "CVPixelBufferPoolCreatePixelBuffer")?;
            // SAFETY: on success the pool handed over a retained buffer.
            Ok(unsafe { CFRetained::from_raw(NonNull::new(raw).ok_or("null pixel buffer")?) })
        }
    }

    /// A pool of NV12 video-range buffers of `size` that Metal can read.
    fn pool((width, height): (u32, u32)) -> Result<CFRetained<CVPixelBufferPool>, String> {
        let number = |n: u32| CFNumber::new_i32(n as i32);
        let (format, width, height) = (number(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange), number(width), number(height));
        let surface = CFDictionary::<CFString, CFType>::from_slices(&[], &[]);
        // SAFETY: the keys are immutable static CFString constants.
        let attributes = unsafe {
            CFDictionary::<CFString, CFType>::from_slices(
                &[
                    kCVPixelBufferPixelFormatTypeKey,
                    kCVPixelBufferWidthKey,
                    kCVPixelBufferHeightKey,
                    kCVPixelBufferIOSurfacePropertiesKey,
                    kCVPixelBufferMetalCompatibilityKey,
                ],
                &[format.as_ref(), width.as_ref(), height.as_ref(), surface.as_ref(), CFBoolean::new(true).as_ref()],
            )
        };
        let mut raw = null_mut();
        // SAFETY: the attributes are a dictionary of CFString keys and
        // `raw` is a valid out-pointer.
        check(unsafe { CVPixelBufferPool::create(None, None, Some(attributes.as_opaque()), NonNull::from(&mut raw)) }, "CVPixelBufferPoolCreate")?;
        // SAFETY: on success the pool is handed over retained.
        Ok(unsafe { CFRetained::from_raw(NonNull::new(raw).ok_or("null pixel buffer pool")?) })
    }

    /// The decoder writes `picture` into the planes of `buffer`.
    pub(super) fn write(buffer: &CVPixelBuffer, decoder: &mut Decoder, picture: Picture) -> Result<(), String> {
        let read_write = CVPixelBufferLockFlags(0);
        // SAFETY: `buffer` is live and no one else holds it.
        check(unsafe { CVPixelBufferLockBaseAddress(buffer, read_write) }, "CVPixelBufferLockBaseAddress")?;
        let written = plane(buffer, 0).and_then(|(luma, luma_len, luma_stride)| {
            let (chroma, chroma_len, chroma_stride) = plane(buffer, 1)?;
            // SAFETY: locked until below, CoreVideo maps each plane's rows at
            // its address, and the two planes do not overlap.
            let (luma, chroma) = unsafe { (std::slice::from_raw_parts_mut(luma, luma_len), std::slice::from_raw_parts_mut(chroma, chroma_len)) };
            decoder.nv12(picture, luma, luma_stride, chroma, chroma_stride)
        });
        // SAFETY: locked above with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(buffer, read_write) };
        written
    }

    /// Where plane `index` of the locked `buffer` is: its address, its
    /// length and its stride.
    fn plane(buffer: &CVPixelBuffer, index: usize) -> Result<(*mut u8, usize, usize), String> {
        let base = CVPixelBufferGetBaseAddressOfPlane(buffer, index).cast::<u8>();
        if base.is_null() {
            return Err(format!("no address for plane {index}"));
        }
        let (stride, rows) = (CVPixelBufferGetBytesPerRowOfPlane(buffer, index), CVPixelBufferGetHeightOfPlane(buffer, index));
        Ok((base, stride * rows, stride))
    }

    /// Tells the GPU how to read the colours of `buffer`.
    fn set_color(buffer: &CVPixelBuffer, color: ColorInfo) {
        // SAFETY: `buffer` is live; keys and values are static CFString constants.
        unsafe {
            let matrix = match color.matrix {
                Matrix::Bt601 => kCVImageBufferYCbCrMatrix_ITU_R_601_4,
                Matrix::Bt709 => kCVImageBufferYCbCrMatrix_ITU_R_709_2,
                Matrix::Bt2020 => kCVImageBufferYCbCrMatrix_ITU_R_2020,
            };
            let transfer = match color.transfer {
                Transfer::Srgb => kCVImageBufferTransferFunction_sRGB,
                Transfer::Bt709 => kCVImageBufferTransferFunction_ITU_R_709_2,
                Transfer::Linear => kCVImageBufferTransferFunction_Linear,
                Transfer::Pq => kCVImageBufferTransferFunction_SMPTE_ST_2084_PQ,
                Transfer::Hlg => kCVImageBufferTransferFunction_ITU_R_2100_HLG,
            };
            buffer.set_attachment(kCVImageBufferYCbCrMatrixKey, matrix.as_ref(), CVAttachmentMode::ShouldPropagate);
            buffer.set_attachment(kCVImageBufferTransferFunctionKey, transfer.as_ref(), CVAttachmentMode::ShouldPropagate);
        }
    }

    fn check(status: CVReturn, call: &str) -> Result<(), String> {
        if status == kCVReturnSuccess { Ok(()) } else { Err(format!("{call}: {status}")) }
    }
}

#[cfg(not(target_os = "macos"))]
mod bytes {
    use rune::native_surface::{ByteFrame, Format};

    use super::*;

    #[derive(Default)]
    pub struct Pictures;

    impl Pictures {
        /// Writes `picture`, held by `decoder`, and hands it to `surface`
        /// as picture `id`.
        pub fn show(&mut self, decoder: &mut Decoder, picture: Picture, surface: &NativeSurface, id: u64) -> Result<(), String> {
            let (w, h) = (picture.width as usize, picture.height as usize);
            let (mut luma, mut chroma) = (vec![0; w * h], vec![0; w * h / 2]);
            decoder.nv12(picture, &mut luma, w, &mut chroma, w)?;
            let frame = ByteFrame { width: picture.width, height: picture.height, format: Format::Nv12Video, color: color(picture), planes: [luma, chroma] };
            surface.push_bytes(frame, id)
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::process::Command;

    use mana_core::playback::VideoCodec;
    use mana_core::playback::ffmpeg::{Media, Read};
    use objc2_core_video::*;

    use super::macos::{Pool, write};
    use super::*;

    /// The first picture of the clip at `path`, held by its decoder.
    fn first_picture(path: &std::path::Path) -> (Decoder, Picture) {
        let mut media = Media::open(path).unwrap();
        let mut decoder = Decoder::video(VideoCodec::H264).unwrap();
        while let Read::Video { data, pts_us, .. } = media.read().unwrap() {
            assert!(decoder.send(data, pts_us.unwrap() * 1000).unwrap());
            if let Some(picture) = decoder.picture().unwrap() {
                return (decoder, picture);
            }
        }
        decoder.drain().unwrap();
        let picture = decoder.picture().unwrap().expect("a picture");
        (decoder, picture)
    }

    #[test]
    fn a_picture_in_a_pooled_buffer_has_the_bytes_of_one_written_in_memory() {
        // 1000 pixels wide: CoreVideo pads the rows, so they land at a stride.
        let path = std::env::temp_dir().join(format!("mana-pictures-{}.ts", std::process::id()));
        let made = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc=size=1000x562:rate=25:duration=0.2"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()
            .expect("the ffmpeg command");
        assert!(made.success());
        let (mut decoder, picture) = first_picture(&path);
        let (w, h) = (picture.width as usize, picture.height as usize);
        let (mut luma, mut chroma) = (vec![0; w * h], vec![0; w * h / 2]);
        decoder.nv12(picture, &mut luma, w, &mut chroma, w).unwrap();
        let (mut decoder, picture) = first_picture(&path);
        let _ = std::fs::remove_file(&path);
        let mut pool = Pool::default();
        let buffer = pool.buffer(picture).unwrap();
        write(&buffer, &mut decoder, picture).unwrap();
        let read_only = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY: the buffer is live and read only while locked.
        unsafe {
            assert_eq!(CVPixelBufferLockBaseAddress(&buffer, read_only), kCVReturnSuccess);
            for (index, plane, rows) in [(0, &luma, h), (1, &chroma, h / 2)] {
                let base = CVPixelBufferGetBaseAddressOfPlane(&buffer, index).cast::<u8>();
                let stride = CVPixelBufferGetBytesPerRowOfPlane(&buffer, index);
                assert!(stride > w, "rows padded to {stride}");
                for row in 0..rows {
                    let written = std::slice::from_raw_parts(base.add(row * stride), w);
                    assert_eq!(written, &plane[row * w..(row + 1) * w], "plane {index}, row {row}");
                }
            }
            CVPixelBufferUnlockBaseAddress(&buffer, read_only);
        }
    }
}
