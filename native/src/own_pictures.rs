// pictures that come with the app instead of from the internet, like the module store's box and the icons of the modules inside it

use image::{DynamicImage, RgbaImage};
use mochy_core::modules::{built_in, Module};

pub(crate) const BOX: &str = "app-art:box";
const MODULE: &str = "module-art:";

// where a module's icon is, none when it has none and something drawn stands in
pub(crate) fn module_icon(module: &Module) -> Option<String> {
    let icon = module.icon.clone()?;
    Some(if module.is_built_in() { format!("{MODULE}{}", module.id) } else { icon })
}

// none when the address isn't one of ours, and some none when it is but there's no such picture
pub(crate) fn find(url: &str) -> Option<Option<Vec<u8>>> {
    if let Some(id) = url.strip_prefix(MODULE) {
        return Some(built_in::file(id, "icon.svg").map(|svg| svg.as_bytes().to_vec()));
    }
    (url == BOX).then(|| Some(include_bytes!("../assets/modules-box.webp").to_vec()))
}

// an svg drawn at the size it's needed, none for any other kind of picture
pub(crate) fn drawn(bytes: &[u8], size: u32) -> Option<DynamicImage> {
    use resvg::{tiny_skia, usvg};
    let svg = std::str::from_utf8(bytes).ok().filter(|text| ["<svg", "<?xml"].iter().any(|start| text.trim_start().starts_with(start)))?;
    // icons that take the colour around them sit on dark tiles here
    let svg = svg.replace("currentColor", "#ffffff");
    let mut options = usvg::Options::default();
    // a drawing can point at other files, and one from somebody's module has no business reading those
    options.image_href_resolver.resolve_string = Box::new(|_, _| None);
    let tree = usvg::Tree::from_str(&svg, &options).ok()?;
    let (wide, tall) = (tree.size().width(), tree.size().height());
    let fit = size.clamp(1, 1024) as f32 / wide.max(tall);
    let mut pixmap = tiny_skia::Pixmap::new((wide * fit).ceil() as u32, (tall * fit).ceil() as u32)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(fit, fit), &mut pixmap.as_mut());
    let straight = pixmap.pixels().iter().flat_map(|pixel| {
        let color = pixel.demultiply();
        [color.red(), color.green(), color.blue(), color.alpha()]
    });
    RgbaImage::from_raw(pixmap.width(), pixmap.height(), straight.collect()).map(DynamicImage::ImageRgba8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_module_with_an_icon_can_draw_it() {
        let modules = mochy_core::modules::load(&std::env::temp_dir().join("mochy-no-modules-here"));
        for module in modules.iter().filter(|module| module.is_built_in()) {
            let Some(url) = module_icon(module) else { continue };
            let bytes = find(&url).flatten().unwrap_or_else(|| panic!("{} has no picture", module.id));
            let picture = drawn(&bytes, 64).or_else(|| image::load_from_memory(&bytes).ok()).unwrap_or_else(|| panic!("{} can't be drawn", module.id));
            assert!(picture.to_rgba8().pixels().any(|pixel| pixel.0[3] > 200), "{}", module.id);
        }
        assert!(image::load_from_memory(&find(BOX).flatten().unwrap()).is_ok());
    }

    #[test]
    fn photos_are_left_to_the_other_decoder() {
        assert!(drawn(&find(BOX).flatten().unwrap(), 64).is_none());
    }
}
