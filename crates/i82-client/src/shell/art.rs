use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use i82_formats::image_fmt::decode_texture_by_ext;
use i82_vfs::VfsProvider;

type DecodedSpriteQueue = Arc<Mutex<VecDeque<(String, u32, u32, Vec<u8>)>>>;

#[derive(Resource)]
pub struct ShellArtCache {
    /// Car paints: their alpha is gloss, not see-through.
    solid: HashSet<String>,
    pub handles: HashMap<String, Handle<Image>>,
    /// A number for the pixels of each loaded picture, to tell copies apart.
    pixels: HashMap<String, u64>,
    in_flight_http: HashSet<String>,
    retry_counts: HashMap<String, u8>,
    pending_decoded: DecodedSpriteQueue,
    failed_http: Arc<Mutex<VecDeque<String>>>,
    pub base_url: String,
    pub loaded_any_new: bool,
}

impl ShellArtCache {
    pub fn new(base_url: String) -> Self {
        Self {
            solid: HashSet::new(),
            handles: HashMap::new(),
            pixels: HashMap::new(),
            in_flight_http: HashSet::new(),
            retry_counts: HashMap::new(),
            pending_decoded: Arc::new(Mutex::new(VecDeque::new())),
            failed_http: Arc::new(Mutex::new(VecDeque::new())),
            base_url,
            loaded_any_new: false,
        }
    }

    pub fn get(&self, name: &str) -> Option<Handle<Image>> {
        self.handles.get(&name.to_ascii_lowercase()).cloned()
    }

    pub fn pixels(&self, name: &str) -> Option<u64> {
        self.pixels.get(&name.trim().to_ascii_lowercase()).copied()
    }

    /// The garage photo of a car, or a blank one with a question mark: the game never took
    /// pictures of its helicopter, saucer and robot.
    pub fn car_photo(
        &mut self,
        name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Handle<Image> {
        if let Some(photo) = self.ensure(name, vfs, images) {
            return photo;
        }
        let blank = self.handles.entry("?".into()).or_insert_with(|| {
            let (w, h, rgba) = blank_photo();
            insert_rgba_image(images, w, h, rgba)
        });
        blank.clone()
    }

    pub fn ensure_paint(
        &mut self,
        name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let key = name.trim().to_ascii_lowercase();
        if self.solid.insert(key.clone()) {
            self.forget(&key);
        }
        self.ensure(name, vfs, images)
    }

    /// Of a paint only the colours count.
    fn without_gloss(&self, key: &str, rgba: &mut [u8]) {
        if self.solid.contains(key) {
            for px in rgba.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }
    }

    pub fn ensure(
        &mut self,
        name: &str,
        vfs: &dyn VfsProvider,
        images: &mut Assets<Image>,
    ) -> Option<Handle<Image>> {
        let key = name.trim().to_ascii_lowercase();
        if key.is_empty() {
            return None;
        }
        if let Some(h) = self.handles.get(&key) {
            return Some(h.clone());
        }
        if let Ok(bytes) = vfs.read_bytes(&key)
            && let Ok(mut dec) = decode_texture_by_ext(&key, &bytes)
        {
            // Both see-through pinks of the menu art, as the server clears them for browsers.
            if key.ends_with(".rim") {
                for [r, g, b, a] in dec.rgba8.as_chunks_mut::<4>().0 {
                    if *r >= 244 && *b >= 244 && (*g <= 12 || (122..=138).contains(g)) {
                        *a = 0;
                    }
                }
            }
            self.pixels.insert(key.clone(), pixel_number(&dec.rgba8));
            self.without_gloss(&key, &mut dec.rgba8);
            let h = insert_rgba_image(images, dec.width, dec.height, dec.rgba8);
            self.handles.insert(key, h.clone());
            return Some(h);
        }
        const MAX_ART_RETRIES: u8 = 3;
        let retries = self.retry_counts.get(&key).copied().unwrap_or(0);
        if !self.in_flight_http.contains(&key)
            && retries < MAX_ART_RETRIES
            && !self.base_url.is_empty()
        {
            self.in_flight_http.insert(key.clone());
            let base = self.base_url.trim_end_matches('/');
            let url = format!("{base}/assets/ui/{key}");
            let queue = self.pending_decoded.clone();
            let failed = self.failed_http.clone();
            let req = ehttp::Request::get(url);
            let key_clone = key.clone();
            ehttp::fetch(req, move |res| {
                if let Ok(resp) = res
                    && resp.ok
                    && let Ok(dec) = decode_texture_by_ext("sprite.png", &resp.bytes)
                {
                    queue
                        .lock()
                        .unwrap()
                        .push_back((key_clone, dec.width, dec.height, dec.rgba8));
                } else {
                    failed.lock().unwrap().push_back(key_clone);
                }
            });
        }
        None
    }

    /// The file behind this name was replaced.
    pub fn forget(&mut self, name: &str) {
        self.handles.remove(name);
        self.pixels.remove(name);
    }

    pub fn preload_core(&mut self, vfs: &dyn VfsProvider, images: &mut Assets<Image>) {
        for name in [
            "smannbg.rim",
            "smannwn.rim",
            "smanstu2.rim",
            "smanstu3.rim",
            "smanstu4.rim",
            "logload1.bmp",
            "logload2.bmp",
            "redbar.tga",
            "ldscrn.bmp",
            "loadbar.bmp",
            "lfhhead.tga",
            "socredit.rim",
            "siaaibg2.rim",
            "svcwbg01.rim",
            "svcwbg02.rim",
            "svcwbg03.rim",
            "svcwcr01.rim",
            "svcwcr04.rim",
            "svcwlb01.rim",
            "svcgric0.rim",
            "svcgric1.rim",
            "svcgric2.rim",
            "svcgric3.rim",
            "svcgric4.rim",
            "svc_bn11.rim",
            "svc_bn12.rim",
            "svc_bn13.rim",
            "smplbybg.rim",
            "sopwnbg1.rim",
            "sgvcrp01.rim",
            "stropbg1.rim",
            "smannn11.rim",
            "smannn12.rim",
            "smannn13.rim",
            "ssbnm11.rim",
            "ssbnm12.rim",
            "ssbnm13.rim",
            "sgbnrd11.rim",
            "sgbnrd12.rim",
            "sgbnrd13.rim",
            "sgbnor11.rim",
            "sgbnor12.rim",
            "sgbnor13.rim",
            "sgbnbl11.rim",
            "sgbnbl12.rim",
            "sgbnbl13.rim",
            "sgbngr11.rim",
            "sgbngr12.rim",
            "sgbngr13.rim",
            "litsnap.rim",
            "fiasnap.rim",
            "vansnap.rim",
            "bussnap.rim",
            "delsnap.rim",
            "persnap.rim",
            "cftbik01.rim",
            "sgrlgbm1.rim",
            "sgrlghd1.rim",
            "sgrlgrf1.rim",
            "sgrlgtr1.rim",
            "sgrmdbm1.rim",
            "sgrmdhd1.rim",
            "sgrmdrf1.rim",
            "sgrsmbm1.rim",
            "sgrsmhd1.rim",
            "sgrsmrf1.rim",
            "sgrtkbm1.rim",
            "sgrtkhd1.rim",
            "sgrtkrf1.rim",
            "sgrtktr1.rim",
        ] {
            let _ = self.ensure(name, vfs, images);
        }
    }

    pub fn poll_async_uploads(&mut self, images: &mut Assets<Image>) -> bool {
        let failed: Vec<String> = self.failed_http.lock().unwrap().drain(..).collect();
        for key in failed {
            self.in_flight_http.remove(&key);
            let entry = self.retry_counts.entry(key).or_insert(0);
            *entry = entry.saturating_add(1);
        }
        let items: Vec<(String, u32, u32, Vec<u8>)> =
            self.pending_decoded.lock().unwrap().drain(..).collect();
        if items.is_empty() {
            return false;
        }
        for (key, w, h, mut rgba) in items {
            self.in_flight_http.remove(&key);
            self.retry_counts.remove(&key);
            self.pixels.insert(key.clone(), pixel_number(&rgba));
            self.without_gloss(&key, &mut rgba);
            let handle = insert_rgba_image(images, w, h, rgba);
            self.handles.insert(key, handle);
        }
        self.loaded_any_new = true;
        true
    }
}

fn pixel_number(rgba8: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    rgba8.hash(&mut hasher);
    hasher.finish()
}

fn insert_rgba_image(
    images: &mut Assets<Image>,
    width: u32,
    height: u32,
    rgba8: Vec<u8>,
) -> Handle<Image> {
    let img = Image::new(
        Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba8,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    images.add(img)
}

/// White paper, a dark picture in it, and a question mark.
fn blank_photo() -> (u32, u32, Vec<u8>) {
    const MARK: [u8; 7] = [0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0, 0b00100];
    let (w, h) = (220u32, 183u32);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let in_picture = (34..180).contains(&x) && (18..130).contains(&y);
            // Clear around the paper, as the real photos are.
            let on_paper = (24..190).contains(&x) && (8..176).contains(&y);
            let (col, row) = (x.wrapping_sub(77) / 12, y.wrapping_sub(32) / 12);
            let in_mark = col < 5 && row < 7 && MARK[row as usize] >> (4 - col) & 1 == 1;
            rgba.extend(match (in_picture, in_mark) {
                (true, true) => [110, 130, 120, 255],
                (true, false) => [22, 26, 26, 255],
                _ if on_paper => [215, 215, 210, 255],
                _ => [0; 4],
            });
        }
    }
    (w, h, rgba)
}
