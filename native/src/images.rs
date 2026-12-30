//! Background decoding of pictures and plans into textures, with a memory budget.

use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use regex::Regex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// Decoded pixels kept in memory before the least recently used textures are dropped.
const BUDGET: usize = 220 << 20;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    /// Picture file scaled down so that its longer side does not exceed the limit (0 = full size).
    File(PathBuf, u32),
    /// SVG plan: file, shown layer groups, and the rendered region in plan fractions with pixel size.
    Svg(PathBuf, Vec<String>, [u32; 4], [u32; 2]),
}

enum Slot {
    Pending,
    Failed,
    Ready { tex: TextureHandle, used: u64, bytes: usize },
}

pub struct Images {
    ctx: Context,
    jobs: Sender<Key>,
    svg_jobs: Sender<Key>,
    done: Receiver<(Key, Option<ColorImage>)>,
    slots: HashMap<Key, Slot>,
    frame: u64,
    bytes: usize,
}

fn decode(path: &Path, max: u32) -> Option<ColorImage> {
    let img = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let img = if max > 0 && (img.width() > max || img.height() > max) { img.thumbnail(max, max) } else { img };
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// Make exactly the listed layer groups visible in the plan's SVG source.
fn show_layers(svg: &str, shown: &[String]) -> String {
    let group = Regex::new(r#"<g\b[^>]*\bdata-layer="([^"]*)"[^>]*>"#).unwrap();
    group
        .replace_all(svg, |c: &regex::Captures| {
            let tag = c[0].replace(r#" display="none""#, "");
            // A group kept with another one (the first floor with the ground) follows that group.
            let owner = tag.split("data-keep-with-group=\"").nth(1).and_then(|t| t.split('"').next());
            let keep = shown.iter().any(|s| s == &c[1] || Some(s.as_str()) == owner);
            if keep {
                tag
            } else {
                format!(r#"{} display="none">"#, &tag[..tag.len() - 1])
            }
        })
        .into_owned()
}

struct SvgWorker {
    trees: HashMap<(PathBuf, Vec<String>), Option<resvg::usvg::Tree>>,
}

impl SvgWorker {
    fn render(&mut self, path: &Path, shown: &[String], region: [u32; 4], size: [u32; 2]) -> Option<ColorImage> {
        use resvg::{tiny_skia, usvg};
        let key = (path.to_path_buf(), shown.to_vec());
        if !self.trees.contains_key(&key) {
            if self.trees.len() > 3 {
                self.trees.clear();
            }
            let tree = std::fs::read_to_string(path)
                .ok()
                .and_then(|text| usvg::Tree::from_str(&show_layers(&text, shown), &usvg::Options::default(), &usvg::Resolvers::default()).ok());
            self.trees.insert(key.clone(), tree);
        }
        let tree = self.trees.get(&key)?.as_ref()?;
        let (w, h) = (tree.size().width(), tree.size().height());
        // Region corners are given in millionths of the plan size.
        let f = |v: u32| v as f32 / 1e6;
        let (x0, y0, x1, y1) = (f(region[0]) * w, f(region[1]) * h, f(region[2]) * w, f(region[3]) * h);
        let mut pixmap = tiny_skia::Pixmap::new(size[0].max(1), size[1].max(1))?;
        let (sx, sy) = (size[0] as f32 / (x1 - x0), size[1] as f32 / (y1 - y0));
        let transform = tiny_skia::Transform::from_translate(-x0, -y0).post_scale(sx, sy);
        resvg::render(tree, transform, &mut pixmap.as_mut());
        Some(ColorImage::from_rgba_premultiplied([pixmap.width() as usize, pixmap.height() as usize], pixmap.data()))
    }
}

impl Images {
    pub fn new(ctx: &Context) -> Images {
        let (jobs, job_rx) = channel::<Key>();
        let (svg_jobs, svg_rx) = channel::<Key>();
        let (done_tx, done) = channel();
        let job_rx = Arc::new(Mutex::new(job_rx));
        for _ in 0..2 {
            let (rx, tx, ctx) = (job_rx.clone(), done_tx.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let job = rx.lock().unwrap().recv();
                let Ok(key) = job else { break };
                let img = match &key {
                    Key::File(path, max) => decode(path, *max),
                    Key::Svg(..) => None,
                };
                if tx.send((key, img)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let mut worker = SvgWorker { trees: HashMap::new() };
            while let Ok(mut key) = svg_rx.recv() {
                // Only the newest request matters while the player is zooming.
                while let Ok(newer) = svg_rx.try_recv() {
                    if done_tx.send((key, None)).is_err() {
                        return;
                    }
                    key = newer;
                }
                let img = match &key {
                    Key::Svg(path, shown, region, size) => worker.render(path, shown, *region, *size),
                    Key::File(..) => None,
                };
                if done_tx.send((key, img)).is_err() {
                    break;
                }
                ctx2.request_repaint();
            }
        });
        Images { ctx: ctx.clone(), jobs, svg_jobs, done, slots: HashMap::new(), frame: 0, bytes: 0 }
    }

    /// Call once per frame: take finished pictures and free memory above the budget.
    pub fn begin_frame(&mut self) {
        self.frame += 1;
        while let Ok((key, img)) = self.done.try_recv() {
            let slot = match img {
                Some(img) => {
                    let bytes = img.width() * img.height() * 4;
                    self.bytes += bytes;
                    let options = TextureOptions::LINEAR;
                    Slot::Ready { tex: self.ctx.load_texture(format!("{key:?}"), img, options), used: self.frame, bytes }
                }
                // A superseded plan request may be asked again later.
                None if matches!(key, Key::Svg(..)) => {
                    self.slots.remove(&key);
                    continue;
                }
                None => Slot::Failed,
            };
            self.slots.insert(key, slot);
        }
        if self.bytes > BUDGET {
            let mut old: Vec<(u64, Key, usize)> = self
                .slots
                .iter()
                .filter_map(|(k, s)| match s {
                    Slot::Ready { used, bytes, .. } if *used + 2 < self.frame => Some((*used, k.clone(), *bytes)),
                    _ => None,
                })
                .collect();
            old.sort_by_key(|o| o.0);
            for (_, key, bytes) in old {
                if self.bytes <= BUDGET * 3 / 4 {
                    break;
                }
                self.slots.remove(&key);
                self.bytes -= bytes;
            }
        }
    }

    /// Texture for the key, requesting it in the background on first use.
    pub fn get(&mut self, key: Key) -> Option<TextureHandle> {
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { tex, used, .. }) => {
                *used = self.frame;
                Some(tex.clone())
            }
            Some(_) => None,
            None => {
                let queue = if matches!(key, Key::Svg(..)) { &self.svg_jobs } else { &self.jobs };
                queue.send(key.clone()).ok();
                self.slots.insert(key, Slot::Pending);
                None
            }
        }
    }

    pub fn file(&mut self, path: PathBuf, max: u32) -> Option<TextureHandle> {
        self.get(Key::File(path, max))
    }

    /// Texture only if it is already loaded; never starts work.
    pub fn peek(&mut self, key: &Key) -> Option<TextureHandle> {
        match self.slots.get_mut(key) {
            Some(Slot::Ready { tex, used, .. }) => {
                *used = self.frame;
                Some(tex.clone())
            }
            _ => None,
        }
    }

    pub fn failed(&self, key: &Key) -> bool {
        matches!(self.slots.get(key), Some(Slot::Failed))
    }

    /// Forget a picture, for example after the file was deleted.
    pub fn forget(&mut self, path: &Path) {
        let keys: Vec<Key> = self.slots.keys().filter(|k| matches!(k, Key::File(p, _) if p == path)).cloned().collect();
        for k in keys {
            if let Some(Slot::Ready { bytes, .. }) = self.slots.remove(&k) {
                self.bytes -= bytes;
            }
        }
    }

    pub fn memory(&self) -> usize {
        self.bytes
    }
}

/// Shrink a picture chosen by the player and encode it as JPEG for storage.
pub fn to_jpeg(path: &Path) -> Result<Vec<u8>, String> {
    let img = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|_| "Формат изображения не поддерживается. Подойдут PNG, JPEG и WebP.".to_string())?;
    let img = if img.width() > 1200 || img.height() > 1200 { img.thumbnail(1200, 1200) } else { img };
    let mut out = Vec::new();
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    img.to_rgb8().write_with_encoder(encoder).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layers_are_switched_in_the_svg_source() {
        let svg = r#"<svg><g id="Ground_Level" data-layer="Ground_Level"><g id="First_Floor" data-keep-with-group="Ground_Level" data-layer="First_Floor"></g></g><g id="Second_Floor" class="shadow" data-layer="Second_Floor" display="none"></g><g id="Third_Floor" data-layer="Third_Floor"></g></svg>"#;
        let out = show_layers(svg, &["Ground_Level".into(), "Second_Floor".into()]);
        assert!(out.contains(r#"<g id="Second_Floor" class="shadow" data-layer="Second_Floor">"#));
        assert!(out.contains(r#"data-layer="Third_Floor" display="none">"#));
        assert!(out.contains(r#"<g id="Ground_Level" data-layer="Ground_Level">"#));
        assert!(out.contains(r#"data-layer="First_Floor">"#), "kept with the ground");
        let alone = show_layers(svg, &["Second_Floor".into()]);
        assert!(alone.contains(r#"data-layer="Ground_Level" display="none">"#));
        assert!(alone.contains(r#"data-layer="First_Floor" display="none">"#), "hidden together with the ground");
    }

    #[test]
    fn plan_region_renders() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets/maps/customs0.svg");
        let mut w = SvgWorker { trees: HashMap::new() };
        let img = w.render(&path, &["Ground_Level".into()], [0, 0, 1_000_000, 1_000_000], [400, 200]).unwrap();
        assert_eq!(img.size(), [400, 200]);
        assert!(img.pixels().iter().filter(|p| p.a() > 0).count() > 10_000, "the plan is not blank");
        let part = w.render(&path, &["Ground_Level".into()], [400_000, 400_000, 600_000, 600_000], [300, 300]).unwrap();
        assert_eq!(part.size(), [300, 300]);
    }
}
