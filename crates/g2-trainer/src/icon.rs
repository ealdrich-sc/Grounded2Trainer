//! The window / taskbar icon, taken from the same `app.ico` that build.rs embeds as the exe icon.

/// `assets/app.ico` (also embedded as the exe's icon resource by build.rs).
pub const APP_ICO: &[u8] = include_bytes!("../assets/app.ico");

/// Returns the image data of the largest entry of an .ico file (for PNG-compressed entries, a complete PNG).
pub fn largest_ico_image(ico: &[u8]) -> Option<&[u8]> {
    let u16_at = |o: usize| ico.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |o: usize| ico.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    // ICONDIR: reserved 0, type 1 (icon), count.
    if u16_at(0)? != 0 || u16_at(2)? != 1 {
        return None;
    }
    let count = usize::from(u16_at(4)?);
    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let e = 6 + 16 * i;
        // Width / height bytes: 0 means 256.
        let w = match *ico.get(e)? {
            0 => 256,
            n => u32::from(n),
        };
        let size = u32_at(e + 8)? as usize;
        let offset = u32_at(e + 12)? as usize;
        let data = ico.get(offset..offset.checked_add(size)?)?;
        if best.is_none_or(|(bw, _)| w > bw) {
            best = Some((w, data));
        }
    }
    best.map(|(_, d)| d)
}

/// The window icon, or `None` if it cannot be decoded (eframe then uses its default).
pub fn window_icon() -> Option<eframe::egui::IconData> {
    let png = largest_ico_image(APP_ICO)?;
    eframe::icon_data::from_png_bytes(png).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_256px_png() {
        let png = largest_ico_image(APP_ICO).unwrap();
        assert_eq!(&png[..4], b"\x89PNG");
        let icon = window_icon().unwrap();
        assert_eq!((icon.width, icon.height), (256, 256));
    }

    #[test]
    fn rejects_garbage() {
        assert!(largest_ico_image(b"").is_none());
        assert!(largest_ico_image(b"\0\0\x02\0\x01\0").is_none());
        // One entry pointing past the end.
        let mut bad = vec![0, 0, 1, 0, 1, 0];
        bad.extend_from_slice(&[16, 16, 0, 0, 1, 0, 32, 0, 100, 0, 0, 0, 22, 0, 0, 0]);
        assert!(largest_ico_image(&bad).is_none());
    }
}
