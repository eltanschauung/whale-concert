use gtk::{gdk_pixbuf::Pixbuf, gio, gio::prelude::FileExt};
use std::{path::PathBuf, process::Command};

fn local(uri: &str) -> Option<PathBuf> {
    if !uri.starts_with("file:///") {
        return None;
    }
    let p = gio::File::for_uri(uri).path()?;
    p.is_file().then_some(p)
}

fn average(image: &Pixbuf) -> Option<[u8; 3]> {
    let pixels = image.read_pixel_bytes();
    let stride = image.rowstride() as usize;
    let channels = image.n_channels() as usize;
    let mut total = [0u64; 3];
    let mut weight = 0;
    for y in 0..image.height() as usize {
        let row = pixels.get(y * stride..y * stride + image.width() as usize * channels)?;
        for px in row.chunks_exact(channels) {
            let alpha = u64::from(*px.get(3).unwrap_or(&255));
            for k in 0..3 {
                total[k] += alpha * u64::from(px[k]);
            }
            weight += alpha;
        }
    }
    (weight > 0).then(|| total.map(|sum| ((sum + weight / 2) / weight) as u8))
}

fn embedded(uri: &str) -> Option<[u8; 3]> {
    let file = local(uri)?;
    // Only inspect an attached picture, never sample an ordinary video stream.
    let output = Command::new("timeout")
        .args([
            "2",
            "ffmpeg",
            "-nostdin",
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-i",
        ])
        .arg(file)
        .args([
            "-map",
            "0:v:disp:attached_pic",
            "-frames:v",
            "1",
            "-vf",
            "scale=64:64:flags=area",
            "-pix_fmt",
            "rgba",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.len() != 64 * 64 * 4 {
        return None;
    }
    let image = Pixbuf::from_bytes(
        &gtk::glib::Bytes::from_owned(output.stdout),
        gtk::gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        64,
        64,
        256,
    );
    average(&image)
}
fn nearest(rgb: [u8; 3]) -> &'static str {
    crate::palette::COLORS
        .iter()
        .min_by_key(|(_, v)| {
            let [_, r, g, b] = v.to_be_bytes();
            rgb.into_iter()
                .zip([r, g, b])
                .map(|(x, y)| (i32::from(x) - i32::from(y)).pow(2))
                .sum::<i32>()
        })
        .map_or("gold", |(name, _)| *name)
}
pub fn color(art: &str, media: &str) -> &'static str {
    local(art)
        .and_then(|p| Pixbuf::from_file_at_scale(p, 256, 256, true).ok())
        .and_then(|img| average(&img))
        .or_else(|| embedded(media))
        .map_or("gold", nearest)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cover_colors() {
        let img = Pixbuf::from_bytes(
            &gtk::glib::Bytes::from_static(&[255, 0, 0, 255, 0, 0, 255, 255, 0, 255, 0, 0]),
            gtk::gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            3,
            1,
            12,
        );
        assert_eq!(average(&img), Some([128, 0, 128]));
        assert_eq!(nearest([128, 0, 128]), "purple");
        assert_eq!(nearest([0, 254, 255]), "aqua");
        assert_eq!(color("https://example.invalid/cover", ""), "gold");
    }
}
