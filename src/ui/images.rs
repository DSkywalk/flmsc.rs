//! Covers: downloads them, keeps them on disk and turns them into textures, all in the background.

use super::icons::Icon;
use super::theme;
use crate::api::Client;
use crate::config;
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, Mesh, Rect, Shape, TextureHandle, TextureOptions, Ui,
    Vec2, epaint::RectShape, epaint::Vertex, pos2, vec2,
};
use image::ImageDecoder as _;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime};
use std::{fs, thread};

/// Downloads at the same time.
const WORKERS: usize = 6;

/// Textures kept in memory; the ones not seen for longer are dropped first.
const MAX_TEXTURES: usize = 260;

/// Space that the covers can take on disk.
const MAX_DISK_BYTES: u64 = 400 * 1024 * 1024;

/// Sizes asked to the server, in pixels.
const SIZES: [u32; 4] = [100, 300, 600, 1200];

/// Largest side of the pictures sent to the server, in pixels.
const SENT_SIZE: u32 = 1200;

/// Time that a new cover takes to appear.
const FADE_SECONDS: f64 = 0.15;

/// Which version of a cover.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    id: String,
    size: u32,
    /// Strength of the blur in pixels of the reduced picture; 0 for none.
    blur: u32,
}

/// A cover on its way or ready.
enum Slot {
    Loading,
    Failed,
    Ready { texture: TextureHandle, since: f64 },
}

/// A cover to load and the server that has it.
type Job = (Key, Arc<Client>);

/// What the workers and the interface share.
struct Shared {
    /// Covers to load; the last ones asked for go first, because they are on screen.
    /// Without list when the window has closed, so that the workers end.
    jobs: Mutex<Option<Vec<Job>>>,
    wake: Condvar,
    slots: Mutex<HashMap<Key, (Slot, u64)>>,
}

/// The covers of the app.
pub struct Images {
    shared: Arc<Shared>,
    client: Option<Arc<Client>>,
    icons: HashMap<(Icon, u32, bool), TextureHandle>,
    logo: Option<TextureHandle>,
}

impl Images {
    /// Starts the workers.
    pub fn new(ctx: &egui::Context) -> Self {
        let shared = Arc::new(Shared {
            jobs: Mutex::new(Some(Vec::new())),
            wake: Condvar::new(),
            slots: Mutex::new(HashMap::new()),
        });
        for _ in 0..WORKERS {
            let (shared, ctx) = (Arc::clone(&shared), ctx.clone());
            thread::spawn(move || work(&shared, &ctx));
        }
        thread::spawn(prune_disk);
        Self {
            shared,
            client: None,
            icons: HashMap::new(),
            logo: None,
        }
    }

    /// Changes the server; the covers of the old one are forgotten.
    pub fn set_client(&mut self, client: Option<Arc<Client>>) {
        self.client = client;
        self.clear();
    }

    /// Forgets the covers in memory.
    pub fn clear(&self) {
        *self.shared.jobs.lock().unwrap() = Some(Vec::new());
        self.shared.slots.lock().unwrap().clear();
    }

    /// Forgets everything and ends the workers; it can't be used afterwards.
    pub fn close(&mut self) {
        *self.shared.jobs.lock().unwrap() = None;
        self.shared.wake.notify_all();
        self.shared.slots.lock().unwrap().clear();
        self.icons.clear();
        self.logo = None;
    }

    /// Gives a cover, or asks for it if it isn't there yet.
    ///
    /// Returns the texture and its opacity, which grows when it has just arrived.
    fn texture(&self, ui: &Ui, key: Key) -> Option<(TextureHandle, f32)> {
        let client = self.client.as_ref()?;
        if key.id.is_empty() {
            return None;
        }
        let pass = ui.ctx().cumulative_pass_nr();
        let mut slots = self.shared.slots.lock().unwrap();
        if let Some((slot, seen)) = slots.get_mut(&key) {
            *seen = pass;
            let Slot::Ready { texture, since } = slot else {
                return None;
            };
            let age = ui.input(|input| input.time) - *since;
            let opacity = (age / FADE_SECONDS).clamp(0.0, 1.0) as f32;
            if opacity < 1.0 {
                ui.ctx().request_repaint();
            }
            return Some((texture.clone(), opacity));
        }
        if slots.len() >= MAX_TEXTURES {
            let mut ages: Vec<u64> = slots.values().map(|(_, seen)| *seen).collect();
            ages.sort_unstable();
            let limit = ages[MAX_TEXTURES / 4].min(pass.saturating_sub(2));
            slots.retain(|_, (slot, seen)| *seen > limit || matches!(slot, Slot::Loading));
        }
        slots.insert(key.clone(), (Slot::Loading, pass));
        drop(slots);
        if let Some(jobs) = self.shared.jobs.lock().unwrap().as_mut() {
            jobs.push((key, Arc::clone(client)));
        }
        self.shared.wake.notify_one();
        None
    }

    /// Size to ask for a picture that will be `side` units wide.
    fn size_for(ui: &Ui, side: f32) -> u32 {
        let pixels = (side * ui.pixels_per_point()).round() as u32;
        // A picture a little smaller than its place looks the same and takes a quarter.
        let enough = |size: &&u32| **size * 5 / 4 >= pixels;
        *SIZES.iter().find(enough).unwrap_or(&SIZES[SIZES.len() - 1])
    }

    /// Draws a cover filling a rectangle, or an icon while there is none.
    ///
    /// * `zoom` - Enlarges the picture inside its frame; 1.0 for none.
    pub fn cover(
        &mut self,
        ui: &Ui,
        rect: Rect,
        radius: f32,
        id: &str,
        empty: Icon,
        zoom: f32,
    ) {
        let radius = CornerRadius::same(radius.min(rect.height() / 2.0).round() as u8);
        self.cover_with_corners(ui, rect, radius, id, empty, zoom);
    }

    /// Draws a cover with a different radius in each corner.
    pub fn cover_with_corners(
        &mut self,
        ui: &Ui,
        rect: Rect,
        radius: CornerRadius,
        id: &str,
        empty: Icon,
        zoom: f32,
    ) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let key = Key {
            id: id.to_owned(),
            size: Self::size_for(ui, rect.height()),
            blur: 0,
        };
        let found = self.texture(ui, key);
        if found.as_ref().is_none_or(|(_, opacity)| *opacity < 1.0) {
            ui.painter().rect_filled(rect, radius, theme::SURFACE);
        }
        let Some((texture, opacity)) = found else {
            let side = (rect.height() * 0.4).min(64.0);
            let place = Rect::from_center_size(rect.center(), Vec2::splat(side));
            self.icon(ui, place, empty, theme::alpha(theme::MUTED, 0.5), false);
            return;
        };
        let uv = cover_uv(texture.resolution_vec2(), rect.size(), 0.5, zoom);
        let tint = Color32::WHITE.gamma_multiply(opacity);
        let shape = RectShape::filled(rect, radius, tint).with_texture(texture.id(), uv);
        ui.painter().add(shape);
    }

    /// Gives a cover blurred for a place, and its opacity.
    ///
    /// * `blur` - Radius of the blur on screen.
    fn blurred(&self, ui: &Ui, rect: Rect, id: &str, blur: f32) -> Option<(TextureHandle, f32)> {
        // The picture is reduced to 150 pixels, so its blur is reduced in the same way.
        let scale = 150.0 / rect.width().max(rect.height());
        let key = Key {
            id: id.to_owned(),
            size: 300,
            blur: (blur * scale).round().max(1.0) as u32,
        };
        self.texture(ui, key)
    }

    /// Fills a card with rounded corners with a blurred cover.
    ///
    /// * `blur` - Radius of the blur on screen.
    /// * `light` - Brightness of the picture, from 0 to 1.
    pub fn blurred_card(&self, ui: &Ui, rect: Rect, radius: f32, id: &str, blur: f32, light: f32) {
        let Some((texture, appear)) = self.blurred(ui, rect, id, blur) else {
            return;
        };
        let uv = cover_uv(texture.resolution_vec2(), rect.size(), 0.5, 1.0);
        let tint = Color32::from_gray((255.0 * light) as u8).gamma_multiply(appear);
        let shape = RectShape::filled(rect, radius, tint).with_texture(texture.id(), uv);
        ui.painter().add(shape);
    }

    /// Draws a blurred cover as a background.
    ///
    /// * `blur` - Radius of the blur on screen.
    /// * `opacity` - From 0 to 1.
    /// * `vertical` - Part of the picture that stays centred, from top (0) to bottom (1).
    /// * `fade` - Heights, as parts of the rectangle, where it starts and ends fading out.
    #[allow(clippy::too_many_arguments)]
    pub fn backdrop(
        &self,
        ui: &Ui,
        rect: Rect,
        id: &str,
        blur: f32,
        opacity: f32,
        vertical: f32,
        fade: Option<(f32, f32)>,
    ) {
        let Some((texture, appear)) = self.blurred(ui, rect, id, blur) else {
            return;
        };
        let uv = cover_uv(texture.resolution_vec2(), rect.size(), vertical, 1.0);
        let tint = |part: f32| Color32::WHITE.gamma_multiply(opacity * appear * part);
        let vertex = |pos, uv, color| Vertex { pos, uv, color };
        let mut mesh = Mesh::with_texture(texture.id());
        let (start, end) = fade.unwrap_or((1.0, 2.0));
        for (height, part) in [(0.0, 1.0), (start, 1.0), (end.min(1.0), 0.0)] {
            if fade.is_none() && height == 1.0 && part == 0.0 {
                continue;
            }
            let y = egui::lerp(rect.y_range(), height);
            let v = egui::lerp(uv.y_range(), height);
            mesh.vertices.push(vertex(pos2(rect.left(), y), pos2(uv.left(), v), tint(part)));
            mesh.vertices.push(vertex(pos2(rect.right(), y), pos2(uv.right(), v), tint(part)));
        }
        let rows = mesh.vertices.len() as u32 / 2 - 1;
        for row in 0..rows {
            let i = row * 2;
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i + 1, i + 3, i + 2);
        }
        ui.painter().add(Shape::mesh(mesh));
    }

    /// Draws an icon.
    pub fn icon(&mut self, ui: &Ui, rect: Rect, icon: Icon, color: Color32, filled: bool) {
        if !ui.is_rect_visible(rect) {
            return;
        }
        let pixels = (rect.width() * ui.pixels_per_point()).round().max(1.0) as u32;
        let texture = self.icons.entry((icon, pixels, filled)).or_insert_with(|| {
            let image = render_svg(&icon.svg(filled), pixels);
            ui.ctx().load_texture(format!("{icon:?}"), image, TextureOptions::LINEAR)
        });
        // Aligned to whole pixels, so that its lines are sharp.
        let scale = ui.pixels_per_point();
        let min = (rect.min.to_vec2() * scale).round() / scale;
        let place = Rect::from_min_size(min.to_pos2(), Vec2::splat(pixels as f32 / scale));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), place, uv, color);
    }

    /// Draws the logo of the app.
    pub fn logo(&mut self, ui: &Ui, rect: Rect, radius: f32) {
        let texture = self.logo.get_or_insert_with(|| {
            let image = render_svg(LOGO, 256);
            ui.ctx().load_texture("logo", image, MIPMAPS)
        });
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let shape = RectShape::filled(rect, radius, Color32::WHITE);
        ui.painter().add(shape.with_texture(texture.id(), uv));
    }
}

impl Drop for Images {
    /// Ends the workers.
    fn drop(&mut self) {
        self.close();
    }
}

/// Drawing of the logo.
pub const LOGO: &str = include_str!("../../assets/logo.svg");

/// Smooth reduction of big pictures.
const MIPMAPS: TextureOptions = TextureOptions {
    magnification: egui::TextureFilter::Linear,
    minification: egui::TextureFilter::Linear,
    wrap_mode: egui::TextureWrapMode::ClampToEdge,
    mipmap_mode: Some(egui::TextureFilter::Linear),
};

/// Part of a picture that fills a place without stretching it.
///
/// * `vertical` - Part that is kept when the top or bottom is cut, from 0 to 1.
fn cover_uv(picture: Vec2, place: Vec2, vertical: f32, zoom: f32) -> Rect {
    let (picture_ratio, place_ratio) = (picture.x / picture.y, place.x / place.y);
    let size = if picture_ratio > place_ratio {
        vec2(place_ratio / picture_ratio, 1.0)
    } else {
        vec2(1.0, picture_ratio / place_ratio)
    } / zoom;
    let min = pos2((1.0 - size.x) * 0.5, (1.0 - size.y) * vertical);
    Rect::from_min_size(min, size)
}

/// Draws an SVG as a square picture.
pub fn render_svg(svg: &str, pixels: u32) -> ColorImage {
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &usvg::Resolvers::default()).expect("valid drawing");
    let mut pixmap = tiny_skia::Pixmap::new(pixels, pixels).expect("size over 0");
    let scale = pixels as f32 / tree.size().width();
    let transform = tiny_skia::Transform::from_scale(scale, scale);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let side = pixels as usize;
    ColorImage::from_rgba_premultiplied([side, side], pixmap.data())
}

/// Loads covers until the window closes.
fn work(shared: &Shared, ctx: &egui::Context) {
    loop {
        let (key, client) = {
            let mut jobs = shared.jobs.lock().unwrap();
            loop {
                let Some(list) = jobs.as_mut() else {
                    return;
                };
                match list.pop() {
                    Some(job) => break job,
                    None => jobs = shared.wake.wait(jobs).unwrap(),
                }
            }
        };
        let slot = match load(&key, &client) {
            Some(image) => Slot::Ready {
                texture: ctx.load_texture("cover", image, MIPMAPS),
                since: ctx.input(|input| input.time),
            },
            None => Slot::Failed,
        };
        // If it isn't there, the covers were cleared in the meantime.
        if let Some(entry) = shared.slots.lock().unwrap().get_mut(&key) {
            entry.0 = slot;
        }
        ctx.request_repaint();
    }
}

/// Folder of the covers.
fn folder() -> PathBuf {
    config::cache_dir().join("covers")
}

/// Gives a cover from the disk, downloading it before if it isn't there.
fn read_cover(client: &Client, id: &str, size: u32) -> Option<(PathBuf, Vec<u8>)> {
    if id.is_empty() {
        return None;
    }
    let url = client.session().url;
    let path_of = |size: u32| {
        let hash = Sha256::digest(format!("{url}|{id}|{size}"));
        let name: String = hash.iter().take(16).map(|byte| format!("{byte:02x}")).collect();
        folder().join(name)
    };
    let path = path_of(size);
    if let Ok(bytes) = fs::read(&path) {
        return Some((path, bytes));
    }
    let Ok(mut response) = client.agent().get(client.cover_url(id, size)).call() else {
        // Without connection, the same cover in another size is better than nothing.
        let mut others = SIZES.iter().rev().map(|size| path_of(*size));
        return others.find_map(|path| fs::read(&path).ok().map(|bytes| (path, bytes)));
    };
    let bytes = response.body_mut().with_config().limit(30 << 20).read_to_vec().ok()?;
    // The server answers with a text when it can't give the picture.
    image::guess_format(&bytes).ok()?;
    // The cover is shown even if there is no room for it on the disk.
    _ = config::write_private(&path, &bytes);
    Some((path, bytes))
}

/// Gives the file of a cover, for other programs.
pub fn cover_file(client: &Client, id: &str, size: u32) -> Option<PathBuf> {
    read_cover(client, id, size).map(|(path, _)| path).filter(|path| path.exists())
}

/// Prepares a picture of the user for the server, which doesn't accept the big ones.
///
/// Returns its type and its content.
pub fn picture_to_send(path: &Path) -> image::ImageResult<(&'static str, Vec<u8>)> {
    let mut decoder = image::ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    // The photos of a phone say how they have to be turned.
    let orientation = decoder.orientation()?;
    let mut picture = image::DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    if picture.width().max(picture.height()) > SENT_SIZE {
        picture = picture.thumbnail(SENT_SIZE, SENT_SIZE);
    }
    let mut content = std::io::Cursor::new(Vec::new());
    if picture.color().has_alpha() {
        picture.to_rgba8().write_to(&mut content, image::ImageFormat::Png)?;
        return Ok(("image/png", content.into_inner()));
    }
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut content, 90);
    picture.to_rgb8().write_with_encoder(encoder)?;
    Ok(("image/jpeg", content.into_inner()))
}

/// Loads a cover ready to be shown.
fn load(key: &Key, client: &Client) -> Option<ColorImage> {
    let (_, bytes) = read_cover(client, &key.id, key.size)?;
    let picture = image::load_from_memory(&bytes).ok()?;
    let picture = if key.blur > 0 {
        picture.thumbnail(150, 150).blur(key.blur as f32)
    } else if picture.width().max(picture.height()) > key.size {
        picture.thumbnail(key.size, key.size)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &rgba))
}

/// Deletes the covers kept on disk.
pub fn clear_disk() {
    // It may not exist yet.
    _ = fs::remove_dir_all(folder());
}

/// Deletes the oldest covers when they take too much space.
fn prune_disk() {
    let Ok(entries) = fs::read_dir(folder()) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let data = entry.metadata().ok()?;
            Some((data.modified().ok()?, data.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= MAX_DISK_BYTES {
            return;
        }
        if fs::remove_file(path).is_ok() {
            total -= size;
        }
        // It's not urgent: it leaves the disk free for the covers on screen.
        thread::sleep(Duration::from_millis(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_the_place_without_stretching() {
        let wide = cover_uv(vec2(300.0, 100.0), vec2(50.0, 50.0), 0.5, 1.0);
        assert!((wide.width() - 1.0 / 3.0).abs() < 1e-6 && wide.height() == 1.0);
        let banner = cover_uv(vec2(100.0, 100.0), vec2(400.0, 100.0), 0.3, 1.0);
        assert!((banner.height() - 0.25).abs() < 1e-6 && (banner.top() - 0.225).abs() < 1e-6);
    }

    #[test]
    fn reduces_the_pictures_to_send() {
        let folder = std::env::temp_dir().join(format!("flmusic-picture-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("photo");
        let sent = |picture: image::DynamicImage| {
            picture.save_with_format(&path, image::ImageFormat::Png).unwrap();
            let (kind, content) = picture_to_send(&path).unwrap();
            let sent = image::load_from_memory(&content).unwrap();
            (kind, sent.width(), sent.height(), sent.color().has_alpha())
        };
        let photo = image::DynamicImage::new_rgb8(2400, 1200);
        assert_eq!(sent(photo), ("image/jpeg", 1200, 600, false));
        let drawing = image::DynamicImage::new_rgba8(30, 40);
        assert_eq!(sent(drawing), ("image/png", 30, 40, true));
        fs::write(&path, "not a picture").unwrap();
        assert!(picture_to_send(&path).is_err());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn draws_the_logo_and_the_icons() {
        assert_eq!(render_svg(LOGO, 32).resolution(), [32, 32]);
        let icon = render_svg(&Icon::Play.svg(true), 24);
        assert_eq!(icon.pixels()[12 * 24 + 12], Color32::WHITE);
    }
}
