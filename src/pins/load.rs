use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use anyhow::{Context, Result};
use image::codecs::gif::GifDecoder;
use image::{AnimationDecoder, ImageFormat, ImageReader, RgbaImage};

pub const MIN_DELAY_MS: u32 = 20;
pub const SLOW_DELAY_MS: u32 = 100;

pub fn frame_delay(numer: u32, denom: u32) -> u32 {
    let ms = numer.checked_div(denom).unwrap_or(0);
    if ms < MIN_DELAY_MS { SLOW_DELAY_MS } else { ms }
}

fn is_gif(path: &Path) -> Result<bool> {
    let reader = ImageReader::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .with_guessed_format()?;
    Ok(reader.format() == Some(ImageFormat::Gif))
}

pub fn decode_frames(path: &Path) -> Result<Vec<(RgbaImage, u32)>> {
    if is_gif(path)? {
        let decoder = GifDecoder::new(BufReader::new(File::open(path)?))?;
        let frames = decoder.into_frames().collect_frames()?;
        let out: Vec<_> = frames
            .into_iter()
            .map(|f| {
                let (n, d) = f.delay().numer_denom_ms();
                (f.into_buffer(), frame_delay(n, d))
            })
            .collect();
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Ok(vec![(first_frame(path)?, 0)])
}

pub fn first_frame(path: &Path) -> Result<RgbaImage> {
    let img = ImageReader::open(path)
        .with_context(|| format!("cannot open {}", path.display()))?
        .with_guessed_format()?
        .decode()
        .with_context(|| format!("cannot decode {}", path.display()))?;
    Ok(img.to_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gif_delays_follow_browsers() {
        assert_eq!(frame_delay(0, 1), SLOW_DELAY_MS);
        assert_eq!(frame_delay(10, 1), SLOW_DELAY_MS);
        assert_eq!(frame_delay(70, 1), 70);
        assert_eq!(frame_delay(1, 0), SLOW_DELAY_MS);
    }

    #[test]
    fn decodes_png_and_gif() {
        let dir = std::env::temp_dir().join(format!("screepy-load-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("a.png");
        RgbaImage::from_pixel(4, 3, image::Rgba([1, 2, 3, 255]))
            .save(&png)
            .unwrap();
        let frames = decode_frames(&png).unwrap();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].0.dimensions(), (4, 3));

        let gif = dir.join("b.gif");
        {
            let mut enc = image::codecs::gif::GifEncoder::new(File::create(&gif).unwrap());
            let mk = |c| {
                image::Frame::from_parts(
                    RgbaImage::from_pixel(2, 2, image::Rgba([c, 0, 0, 255])),
                    0,
                    0,
                    image::Delay::from_numer_denom_ms(50, 1),
                )
            };
            enc.encode_frames(vec![mk(10), mk(200)]).unwrap();
        }
        let frames = decode_frames(&gif).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[1].1, 50);
        assert!(decode_frames(&dir.join("missing.png")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
