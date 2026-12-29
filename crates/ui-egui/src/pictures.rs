//! The pictures of people, as their forges show them (#272): asked of the engine for those drawn,
//! and kept as textures. Their initial stands in until one comes, and for who has none.

use std::collections::HashMap;

use egui::{Rect, TextureHandle, vec2};

use crate::App;

/// A forge's host and a user name there.
pub(crate) type Handle = (String, String);

/// The largest side of a picture that is decoded, and of the texture kept.
const MOST: u32 = 1024;
const KEPT: u32 = 128;

#[derive(Default)]
pub(crate) struct Pictures {
    drawn: HashMap<Handle, Option<TextureHandle>>,
}

/// The picture of the person with these user names: of the first that has one.
pub(crate) fn of<'a>(app: &mut App, handles: impl IntoIterator<Item = &'a Handle>) -> Option<TextureHandle> {
    handles.into_iter().find_map(|h| one(app, h))
}

fn one(app: &mut App, handle: &Handle) -> Option<TextureHandle> {
    if let Some(drawn) = app.pictures.drawn.get(handle) {
        return drawn.clone();
    }
    let bytes = app.session.collaborator_picture(&handle.0, &handle.1)?;
    let texture = texcraft_preview::figure::picture(&bytes, MOST, KEPT).ok().map(|i| {
        let pixels = egui::ColorImage::from_rgba_premultiplied([i.width as usize, i.height as usize], &i.rgba);
        app.ctx.load_texture(format!("person:{}@{}", handle.1, handle.0), pixels, egui::TextureOptions::LINEAR)
    });
    app.pictures.drawn.insert(handle.clone(), texture.clone());
    texture
}

/// Each frame: the pictures that came are taken in.
pub(crate) fn tick(app: &mut App) {
    if app.session.poll_profiles() {
        app.ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Paints `picture` as a disc, its middle square when it is not one.
pub(crate) fn paint(ui: &egui::Ui, center: egui::Pos2, radius: f32, picture: &TextureHandle) {
    let size = picture.size_vec2();
    let side = size.min_elem();
    let uv = Rect::from_center_size(egui::pos2(0.5, 0.5), vec2(side / size.x.max(1.0), side / size.y.max(1.0)));
    let rect = Rect::from_center_size(center, vec2(2.0 * radius, 2.0 * radius));
    egui::Image::new((picture.id(), size)).uv(uv).corner_radius(radius.round() as u8).paint_at(ui, rect);
}
