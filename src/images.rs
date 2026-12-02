//! Imágenes de las páginas: se guardan como archivos junto a la biblioteca
//! y se cargan como texturas bajo demanda.

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::Path;

/// Lado máximo de la textura en pantalla; el archivo original se conserva intacto.
const MAX_TEXTURE_SIDE: u32 = 4096;

pub const EXTENSIONS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];

pub fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Guarda una imagen del portapapeles como PNG. Devuelve (nombre de archivo, [ancho, alto]).
pub fn save_color_image(dir: &Path, id: u64, img: &ColorImage) -> Result<(String, [usize; 2]), String> {
    let [w, h] = img.resolution();
    let mut buf = Vec::with_capacity(w * h * 4);
    for c in img.pixels() {
        buf.extend_from_slice(&c.to_srgba_unmultiplied());
    }
    let rgba = image::RgbaImage::from_raw(w as u32, h as u32, buf).ok_or("tamaño de imagen inválido")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = format!("{id}.png");
    rgba.save_with_format(dir.join(&name), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok((name, [w, h]))
}

/// Valida los bytes de un archivo de imagen y guarda una copia con su formato original.
pub fn import_bytes(dir: &Path, id: u64, bytes: &[u8]) -> Result<(String, [usize; 2]), String> {
    let format = image::guess_format(bytes).map_err(|_| "formato de imagen no reconocido")?;
    let img = image::load_from_memory_with_format(bytes, format).map_err(|e| e.to_string())?;
    let ext = format.extensions_str().first().copied().unwrap_or("img");
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let name = format!("{id}.{ext}");
    std::fs::write(dir.join(&name), bytes).map_err(|e| e.to_string())?;
    Ok((name, [img.width() as usize, img.height() as usize]))
}

/// Lee una imagen guardada como `ColorImage` (para copiarla al portapapeles o subirla a la GPU).
pub fn read_color_image(dir: &Path, file: &str) -> Option<ColorImage> {
    let bytes = std::fs::read(dir.join(file)).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?;
    if img.width() > MAX_TEXTURE_SIDE || img.height() > MAX_TEXTURE_SIDE {
        img = img.resize(MAX_TEXTURE_SIDE, MAX_TEXTURE_SIDE, image::imageops::FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

/// Texturas ya cargadas, por nombre de archivo (`None` si no se pudo leer).
#[derive(Default)]
pub struct TextureCache {
    map: HashMap<String, Option<TextureHandle>>,
}

impl TextureCache {
    pub fn get(&mut self, ctx: &egui::Context, dir: &Path, file: &str) -> Option<&TextureHandle> {
        self.map
            .entry(file.to_string())
            .or_insert_with(|| {
                read_color_image(dir, file).map(|img| ctx.load_texture(file, img, TextureOptions::LINEAR))
            })
            .as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Color32;

    fn tmp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("twonote-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn paste_roundtrip() {
        let dir = tmp_dir("paste");
        let img = ColorImage::new([3, 2], vec![Color32::from_rgb(255, 0, 0); 6]);
        let (file, dims) = save_color_image(&dir, 7, &img).unwrap();
        assert_eq!((file.as_str(), dims), ("7.png", [3, 2]));
        let back = read_color_image(&dir, &file).unwrap();
        assert_eq!(back.resolution(), [3, 2]);
        assert_eq!(back.pixels()[0], Color32::from_rgb(255, 0, 0));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn import_validates() {
        let dir = tmp_dir("import");
        assert!(import_bytes(&dir, 1, b"esto no es una imagen").is_err());
        let img = ColorImage::new([4, 4], vec![Color32::BLUE; 16]);
        let (png, _) = save_color_image(&dir, 2, &img).unwrap();
        let bytes = std::fs::read(dir.join(png)).unwrap();
        let (file, dims) = import_bytes(&dir, 3, &bytes).unwrap();
        assert_eq!((file.as_str(), dims), ("3.png", [4, 4]));
        assert!(is_image_path(Path::new("/x/Foto.JPG")) && !is_image_path(Path::new("a.txt")));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
