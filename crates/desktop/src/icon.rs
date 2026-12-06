use std::io::Cursor;

use ksni::Icon;

const ICON_PNG: &[u8] = include_bytes!("../../web/ui/public/icon-192.png");
const TRAY_SIZE: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    None,
    Warn,
    Error,
    Question,
    Disconnected,
}

#[derive(Clone)]
pub struct AppIcon {
    pub width: i32,
    pub height: i32,
    pub rgba: Vec<u8>,
    tray_base: Vec<u8>,
}

impl AppIcon {
    pub fn load() -> Self {
        let decoder = png::Decoder::new(Cursor::new(ICON_PNG));
        let mut reader = decoder.read_info().expect("embedded icon png");
        let mut buf = vec![0; reader.output_buffer_size().expect("icon buffer size")];
        let info = reader.next_frame(&mut buf).expect("icon frame");
        let raw = &buf[..info.buffer_size()];
        let rgba = to_rgba(raw, info.color_type);
        let tray_base = downsample(&rgba, info.width as usize, info.height as usize, TRAY_SIZE);
        Self {
            width: info.width as i32,
            height: info.height as i32,
            rgba,
            tray_base,
        }
    }

    pub fn tray(&self, badge: Badge) -> Icon {
        let mut rgba = self.tray_base.clone();
        if let Some([r, g, b]) = badge_color(badge) {
            draw_dot(&mut rgba, TRAY_SIZE, r, g, b);
        }
        let mut argb = Vec::with_capacity(rgba.len());
        for px in rgba.as_chunks::<4>().0 {
            argb.push(px[3]);
            argb.push(px[0]);
            argb.push(px[1]);
            argb.push(px[2]);
        }
        Icon {
            width: TRAY_SIZE as i32,
            height: TRAY_SIZE as i32,
            data: argb,
        }
    }
}

fn badge_color(badge: Badge) -> Option<[u8; 3]> {
    match badge {
        Badge::None => None,
        Badge::Warn => Some([0xe8, 0xa1, 0x3a]),
        Badge::Error => Some([0xe5, 0x48, 0x4d]),
        Badge::Question => Some([0xb7, 0xa3, 0xf0]),
        Badge::Disconnected => Some([0x7d, 0x77, 0x6f]),
    }
}

fn to_rgba(raw: &[u8], color: png::ColorType) -> Vec<u8> {
    match color {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((raw.len() / 3) * 4);
            for px in raw.as_chunks::<3>().0 {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity(raw.len() * 2);
            for px in raw.as_chunks::<2>().0 {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity(raw.len() * 4);
            for &v in raw {
                out.extend_from_slice(&[v, v, v, 255]);
            }
            out
        }
        png::ColorType::Indexed => panic!("indexed png is unsupported"),
    }
}

fn downsample(src: &[u8], w: usize, h: usize, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let scale_x = w / size;
    let scale_y = h / size;
    let count = (scale_x * scale_y) as u32;
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0u32; 4];
            for sy in 0..scale_y {
                for sx in 0..scale_x {
                    let idx = ((y * scale_y + sy) * w + (x * scale_x + sx)) * 4;
                    for c in 0..4 {
                        sum[c] += src[idx + c] as u32;
                    }
                }
            }
            let dst = (y * size + x) * 4;
            for c in 0..4 {
                out[dst + c] = (sum[c] / count) as u8;
            }
        }
    }
    out
}

fn draw_dot(rgba: &mut [u8], size: usize, r: u8, g: u8, b: u8) {
    let cx = (size as f32) - 6.5;
    let cy = (size as f32) - 6.5;
    let radius = 5.0_f32;
    let ring = 6.5_f32;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;
            if dist <= radius {
                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = 255;
            } else if dist <= ring {
                rgba[idx] = 0x13;
                rgba[idx + 1] = 0x12;
                rgba[idx + 2] = 0x17;
                rgba[idx + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_icon_and_builds_tray_pixmaps() {
        let icon = AppIcon::load();
        assert_eq!(icon.width, 192);
        assert_eq!(icon.height, 192);
        let tray = icon.tray(Badge::Error);
        assert_eq!(tray.width, TRAY_SIZE as i32);
        assert_eq!(tray.height, TRAY_SIZE as i32);
        assert_eq!(tray.data.len(), TRAY_SIZE * TRAY_SIZE * 4);
    }
}
