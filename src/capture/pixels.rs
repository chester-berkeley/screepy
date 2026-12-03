use anyhow::{Result, bail};
use image::{RgbaImage, imageops};
use wayland_client::protocol::{wl_output::Transform, wl_shm::Format};

#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub format: Format,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub y_invert: bool,
}

pub fn to_rgba(data: &[u8], l: &Layout) -> Result<RgbaImage> {
    let bgr = match l.format {
        Format::Xrgb8888 | Format::Argb8888 => true,
        Format::Xbgr8888 | Format::Abgr8888 => false,
        other => bail!("unsupported pixel format {other:?}"),
    };
    let (w, h, stride) = (l.width as usize, l.height as usize, l.stride as usize);
    if stride < w * 4 || data.len() < stride * h {
        bail!("short frame buffer");
    }
    let mut out = Vec::with_capacity(w * h * 4);
    for row in 0..h {
        let src = if l.y_invert { h - 1 - row } else { row };
        let line = &data[src * stride..src * stride + w * 4];
        for px in line.as_chunks::<4>().0 {
            if bgr {
                out.extend_from_slice(&[px[2], px[1], px[0], 255]);
            } else {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
    }
    RgbaImage::from_raw(l.width, l.height, out).ok_or_else(|| anyhow::anyhow!("bad frame size"))
}

pub fn untransform(img: RgbaImage, t: Transform) -> RgbaImage {
    let flipped = matches!(
        t,
        Transform::Flipped | Transform::Flipped90 | Transform::Flipped180 | Transform::Flipped270
    );
    let img = if flipped {
        imageops::flip_horizontal(&img)
    } else {
        img
    };
    match t {
        Transform::_90 | Transform::Flipped90 => imageops::rotate90(&img),
        Transform::_180 | Transform::Flipped180 => imageops::rotate180(&img),
        Transform::_270 | Transform::Flipped270 => imageops::rotate270(&img),
        _ => img,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_xrgb_with_stride_and_invert() {
        let l = Layout {
            format: Format::Xrgb8888,
            width: 1,
            height: 2,
            stride: 8,
            y_invert: true,
        };
        let data = [10, 20, 30, 0, 0, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0, 0];
        let img = to_rgba(&data, &l).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [3, 2, 1, 255]);
        assert_eq!(img.get_pixel(0, 1).0, [30, 20, 10, 255]);
    }

    #[test]
    fn converts_xbgr() {
        let l = Layout {
            format: Format::Xbgr8888,
            width: 1,
            height: 1,
            stride: 4,
            y_invert: false,
        };
        let img = to_rgba(&[1, 2, 3, 0], &l).unwrap();
        assert_eq!(img.get_pixel(0, 0).0, [1, 2, 3, 255]);
    }

    #[test]
    fn rejects_short_buffer() {
        let l = Layout {
            format: Format::Xrgb8888,
            width: 2,
            height: 2,
            stride: 8,
            y_invert: false,
        };
        assert!(to_rgba(&[0; 8], &l).is_err());
    }

    #[test]
    fn rotation_swaps_dimensions() {
        let img = RgbaImage::new(4, 2);
        let r = untransform(img, Transform::_90);
        assert_eq!(r.dimensions(), (2, 4));
    }
}
