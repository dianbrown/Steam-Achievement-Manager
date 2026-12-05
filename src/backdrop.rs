use gpui::{prelude::*, *};
use image::{Frame, ImageFormat, RgbaImage};
use std::sync::Arc;

const GRAIN: u32 = 256;

#[derive(Clone)]
pub struct Backdrop {
    field: Arc<RenderImage>,
    grain: Arc<RenderImage>,
}

impl Backdrop {
    pub fn new() -> Self {
        let mut field = image::load_from_memory_with_format(
            include_bytes!("../assets/backdrop.png"),
            ImageFormat::Png,
        )
        .expect("bundled backdrop decodes")
        .to_rgba8();
        for pixel in field.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        Self {
            field: Arc::new(RenderImage::new(vec![Frame::new(field)])),
            grain: Arc::new(RenderImage::new(vec![Frame::new(grain(GRAIN))])),
        }
    }

    pub fn layer(&self) -> impl IntoElement {
        let Self { field, grain } = self.clone();
        canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let size = field.size(0);
                let (width, height) = (size.width.0.max(1) as f32, size.height.0.max(1) as f32);
                let scale = f32::max(
                    f32::from(bounds.size.width) / width,
                    f32::from(bounds.size.height) / height,
                );
                let cover = Bounds::centered_at(
                    bounds.center(),
                    gpui::size(px(width * scale), px(height * scale)),
                );
                let _ =
                    window.paint_image(bounds, cover, Corners::default(), field.clone(), 0, false);
                let tile = px(GRAIN as f32 / window.scale_factor());
                let mut y = bounds.top();
                while y < bounds.bottom() {
                    let mut x = bounds.left();
                    while x < bounds.right() {
                        let cell = Bounds::new(point(x, y), gpui::size(tile, tile));
                        let _ = window.paint_image(
                            bounds,
                            cell,
                            Corners::default(),
                            grain.clone(),
                            0,
                            false,
                        );
                        x += tile;
                    }
                    y += tile;
                }
            },
        )
        .absolute()
        .size_full()
    }
}

fn grain(side: u32) -> RgbaImage {
    let mut state = 0x9e37_79b9_u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state >> 8) as f32 / (1u32 << 24) as f32
    };
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for _ in 0..side * side {
        let sample = next() + next() + next() + next() - 2.;
        let shade = if sample > 0. { 255 } else { 0 };
        let alpha = (sample.abs() * 26.).min(54.) as u8;
        pixels.extend([shade, shade, shade, alpha]);
    }
    RgbaImage::from_raw(side, side, pixels).expect("grain buffer matches its size")
}

#[cfg(test)]
mod tests {
    use super::grain;

    #[test]
    fn grain_is_fine_monochrome_noise_that_never_hides_the_field() {
        let tile = grain(64);
        let alphas: Vec<f32> = tile.pixels().map(|pixel| pixel[3] as f32).collect();
        assert!(
            tile.pixels()
                .all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2])
        );
        assert!(alphas.iter().all(|&alpha| alpha <= 54.));
        let mean = alphas.iter().sum::<f32>() / alphas.len() as f32;
        assert!((6. ..16.).contains(&mean), "mean grain opacity {mean}");
        let light = tile.pixels().filter(|pixel| pixel[0] == 255).count();
        assert!((light as f32 / alphas.len() as f32 - 0.5).abs() < 0.05);
    }
}
