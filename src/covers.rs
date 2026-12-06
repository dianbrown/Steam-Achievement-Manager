use crate::fetch::{self, Fetched};
use gpui::RenderImage;
use image::{
    DynamicImage, Frame, ImageReader, Limits, RgbaImage,
    imageops::{self, FilterType},
};
use std::{
    collections::{HashMap, VecDeque},
    env, fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
};

pub const TILE: (u32, u32) = (640, 384);
const HERO_WIDTH: u32 = 1600;
const LOGO_BOX: (u32, u32) = (720, 300);
const KEEP: usize = 48;
const FLAT_NAMES: [&str; 4] = [
    "header.jpg",
    "library_header.jpg",
    "library_capsule.jpg",
    "library_600x900.jpg",
];

#[derive(Clone)]
pub struct Cover {
    pub image: Arc<RenderImage>,
    pub titled: bool,
}

pub struct Hero {
    pub art: Arc<RenderImage>,
    pub logo: Option<Arc<RenderImage>>,
}

impl Hero {
    pub fn images(self) -> impl Iterator<Item = Arc<RenderImage>> {
        Some(self.art).into_iter().chain(self.logo)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Local,
    Remote,
}

impl Source {
    fn lane(self) -> usize {
        match self {
            Self::Local => 0,
            Self::Remote => 1,
        }
    }
}

const JOB_LIMITS: [usize; 2] = [4, 2];

pub enum Outcome {
    Ready(Cover),
    Missing,
    Offline,
}

enum Slot {
    Waiting(Source),
    Running(Source),
    Ready(Cover),
    Missing,
}

pub enum View<'a> {
    Pending,
    Ready(&'a Cover),
    Missing,
}

#[derive(Default)]
pub struct Covers {
    root: Option<PathBuf>,
    slots: HashMap<u32, Slot>,
    waiting: [Vec<u32>; 2],
    running: [usize; 2],
    recent: VecDeque<u32>,
    offline: bool,
    on_screen: usize,
}

impl Covers {
    pub fn fit_screen(&mut self, tiles: usize) {
        self.on_screen = tiles;
    }

    fn budget(&self) -> usize {
        KEEP.max(self.on_screen * 2)
    }

    pub fn root(&self) -> Option<PathBuf> {
        self.root.clone()
    }

    pub fn reset(
        &mut self,
        root: Option<PathBuf>,
        ready: Vec<(u32, Cover)>,
    ) -> Vec<Arc<RenderImage>> {
        self.offline = false;
        let mut stale = if self.root == root {
            self.slots.retain(|_, slot| !matches!(slot, Slot::Missing));
            vec![]
        } else {
            self.recent.clear();
            self.slots
                .drain()
                .filter_map(|(_, slot)| match slot {
                    Slot::Ready(cover) => Some(cover.image),
                    _ => None,
                })
                .collect()
        };
        self.root = root;
        for (id, cover) in ready {
            if matches!(self.slots.get(&id), Some(Slot::Ready(_))) {
                stale.push(cover.image);
            } else {
                self.slots.insert(id, Slot::Ready(cover));
                self.recent.push_back(id);
            }
        }
        stale
    }

    pub fn view(&mut self, id: u32) -> View<'_> {
        match self.slots.get(&id) {
            None => {
                self.slots.insert(id, Slot::Waiting(Source::Local));
                self.waiting[Source::Local.lane()].push(id);
                return View::Pending;
            }
            Some(Slot::Ready(_)) => {
                if let Some(at) = self.recent.iter().position(|&seen| seen == id) {
                    self.recent.remove(at);
                }
                self.recent.push_back(id);
            }
            Some(_) => {}
        }
        match &self.slots[&id] {
            Slot::Ready(cover) => View::Ready(cover),
            Slot::Missing => View::Missing,
            _ => View::Pending,
        }
    }

    pub fn start(&mut self, wanted: impl Fn(u32) -> bool) -> Vec<(u32, Source)> {
        let mut jobs = vec![];
        for source in [Source::Local, Source::Remote] {
            let lane = source.lane();
            while self.running[lane] < JOB_LIMITS[lane] {
                let Some(id) = self.waiting[lane].pop() else {
                    break;
                };
                if !matches!(self.slots.get(&id), Some(Slot::Waiting(queued)) if *queued == source)
                {
                    continue;
                }
                if !wanted(id) {
                    self.slots.remove(&id);
                    continue;
                }
                self.slots.insert(id, Slot::Running(source));
                self.running[lane] += 1;
                jobs.push((id, source));
            }
        }
        jobs
    }

    pub fn finish(&mut self, id: u32, source: Source, outcome: Outcome) -> Vec<Arc<RenderImage>> {
        let lane = source.lane();
        self.running[lane] = self.running[lane].saturating_sub(1);
        if !matches!(self.slots.get(&id), Some(Slot::Running(running)) if *running == source) {
            return match outcome {
                Outcome::Ready(cover) => vec![cover.image],
                _ => vec![],
            };
        }
        match outcome {
            Outcome::Ready(cover) => {
                self.slots.insert(id, Slot::Ready(cover));
                self.recent.push_back(id);
                let mut evicted = vec![];
                while self.recent.len() > self.budget() {
                    let Some(old) = self.recent.pop_front() else {
                        break;
                    };
                    if let Some(Slot::Ready(cover)) = self.slots.remove(&old) {
                        evicted.push(cover.image);
                    }
                }
                evicted
            }
            Outcome::Missing if source == Source::Local && !self.offline => {
                self.slots.insert(id, Slot::Waiting(Source::Remote));
                self.waiting[Source::Remote.lane()].push(id);
                vec![]
            }
            Outcome::Missing => {
                self.slots.insert(id, Slot::Missing);
                vec![]
            }
            Outcome::Offline => {
                self.offline = true;
                self.slots.insert(id, Slot::Missing);
                for waiting in self.waiting[Source::Remote.lane()].drain(..) {
                    if matches!(
                        self.slots.get(&waiting),
                        Some(Slot::Waiting(Source::Remote))
                    ) {
                        self.slots.insert(waiting, Slot::Missing);
                    }
                }
                vec![]
            }
        }
    }
}

#[derive(Default)]
struct Art {
    hero: Option<Vec<u8>>,
    logo: Option<Vec<u8>>,
    flat: Option<Vec<u8>>,
}

fn art_files(root: &Path, app: u32) -> Vec<PathBuf> {
    let cache = root.join("appcache").join("librarycache");
    let mut files = vec![];
    if let Ok(entries) = fs::read_dir(cache.join(app.to_string())) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if let Ok(inner) = fs::read_dir(&path) {
                    files.extend(inner.flatten().map(|entry| entry.path()));
                }
            } else {
                files.push(path);
            }
        }
    }
    files.extend(
        ["library_hero.jpg", "logo.png"]
            .into_iter()
            .chain(FLAT_NAMES)
            .map(|name| cache.join(format!("{app}_{name}"))),
    );
    files
}

fn local_art(root: &Path, app: u32) -> Art {
    let files = art_files(root, app);
    let read = |names: &[&str]| {
        names.iter().find_map(|name| {
            let legacy = format!("{app}_{name}");
            files
                .iter()
                .filter(|path| {
                    path.file_name()
                        .and_then(|file| file.to_str())
                        .is_some_and(|file| {
                            file.eq_ignore_ascii_case(name) || file.eq_ignore_ascii_case(&legacy)
                        })
                })
                .find_map(|path| fs::read(path).ok())
        })
    };
    let hero = read(&["library_hero.jpg"]);
    let logo = hero.as_ref().and_then(|_| read(&["logo.png"]));
    let flat = if hero.is_none() {
        read(&FLAT_NAMES)
    } else {
        None
    };
    Art { hero, logo, flat }
}

fn download_dir() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA").map(|dir| {
        PathBuf::from(dir)
            .join("Steam Achievement Manager")
            .join("covers")
    })
}

fn remote_art(app: u32) -> Result<Art, ()> {
    let folder = download_dir().map(|dir| dir.join(app.to_string()));
    let fetch = |name: &str| -> Result<Option<Vec<u8>>, ()> {
        if let Some(saved) = folder
            .as_ref()
            .and_then(|dir| fs::read(dir.join(name)).ok())
        {
            return Ok(Some(saved));
        }
        match fetch::store_asset(app, name) {
            Fetched::Body(bytes) => {
                if let Some(dir) = &folder
                    && fs::create_dir_all(dir).is_ok()
                {
                    let _ = fs::write(dir.join(name), &bytes);
                }
                Ok(Some(bytes))
            }
            Fetched::Absent => Ok(None),
            Fetched::Offline => Err(()),
        }
    };
    let hero = fetch("library_hero.jpg")?;
    if hero.is_some() {
        let logo = fetch("logo.png")?;
        return Ok(Art {
            hero,
            logo,
            flat: None,
        });
    }
    Ok(Art {
        flat: fetch("header.jpg")?,
        ..Art::default()
    })
}

pub fn load(root: Option<&Path>, app: u32, source: Source) -> Outcome {
    let art = match source {
        Source::Local => root.map(|root| local_art(root, app)).unwrap_or_default(),
        Source::Remote => match remote_art(app) {
            Ok(art) => art,
            Err(()) => return Outcome::Offline,
        },
    };
    compose(&art).map_or(Outcome::Missing, Outcome::Ready)
}

pub fn preload(root: &Path, apps: &[u32]) -> Vec<(u32, Cover)> {
    let lane = apps.len().div_ceil(JOB_LIMITS[Source::Local.lane()]).max(1);
    thread::scope(|scope| {
        apps.chunks(lane)
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|&app| match load(Some(root), app, Source::Local) {
                            Outcome::Ready(cover) => Some((app, cover)),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|job| job.join().unwrap_or_default())
            .collect()
    })
}

pub fn hero(root: &Path, app: u32) -> Option<Hero> {
    let files = art_files(root, app);
    let read = |name: &str| {
        files
            .iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|file| file.to_str())
                    .is_some_and(|file| file.eq_ignore_ascii_case(name) || file.ends_with(name))
            })
            .find_map(|path| fs::read(path).ok())
            .or_else(|| {
                download_dir().and_then(|dir| fs::read(dir.join(app.to_string()).join(name)).ok())
            })
    };
    let art = decode(&read("library_hero.jpg")?)?;
    let width = art.width().min(HERO_WIDTH);
    let height = (art.height() as u64 * width as u64 / art.width().max(1) as u64).max(1) as u32;
    let logo = read("logo.png")
        .and_then(|bytes| decode(&bytes))
        .map(|logo| {
            render(
                logo.resize(LOGO_BOX.0, LOGO_BOX.1, FilterType::CatmullRom)
                    .into_rgba8(),
            )
        });
    Some(Hero {
        art: render(
            art.resize_exact(width, height, FilterType::Triangle)
                .into_rgba8(),
        ),
        logo,
    })
}

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

fn compose(art: &Art) -> Option<Cover> {
    let (width, height) = TILE;
    if let Some(hero) = art.hero.as_deref().and_then(decode) {
        let mut tile = cover_fit(&hero, width, height);
        let titled = art
            .logo
            .as_deref()
            .and_then(decode)
            .map(|logo| center_logo(&mut tile, &logo))
            .is_some();
        return Some(Cover {
            image: render(tile),
            titled,
        });
    }
    let flat = art.flat.as_deref().and_then(decode)?;
    Some(Cover {
        image: render(frame_fit(&flat, width, height)),
        titled: true,
    })
}

fn cover_fit(image: &DynamicImage, width: u32, height: u32) -> RgbaImage {
    let (source_width, source_height) = (image.width().max(1), image.height().max(1));
    let (crop_width, crop_height) =
        if source_width as u64 * height as u64 > source_height as u64 * width as u64 {
            (
                (source_height as u64 * width as u64 / height as u64).max(1) as u32,
                source_height,
            )
        } else {
            (
                source_width,
                (source_width as u64 * height as u64 / width as u64).max(1) as u32,
            )
        };
    image
        .crop_imm(
            (source_width - crop_width) / 2,
            (source_height - crop_height) / 2,
            crop_width,
            crop_height,
        )
        .resize_exact(width, height, FilterType::Triangle)
        .into_rgba8()
}

fn center_logo(tile: &mut RgbaImage, logo: &DynamicImage) {
    let fit = logo
        .resize(
            tile.width() * 3 / 5,
            tile.height() * 11 / 25,
            FilterType::CatmullRom,
        )
        .into_rgba8();
    let x = (tile.width() - fit.width().min(tile.width())) / 2;
    let y = (tile.height() - fit.height().min(tile.height())) / 2;
    imageops::overlay(tile, &fit, x.into(), y.into());
}

fn frame_fit(image: &DynamicImage, width: u32, height: u32) -> RgbaImage {
    let mut tile = image
        .resize_exact(12, 8, FilterType::Triangle)
        .resize_exact(width, height, FilterType::Triangle)
        .into_rgba8();
    let fit = image
        .resize(width, height, FilterType::CatmullRom)
        .into_rgba8();
    let x = (width - fit.width().min(width)) / 2;
    let y = (height - fit.height().min(height)) / 2;
    imageops::overlay(&mut tile, &fit, x.into(), y.into());
    tile
}

pub fn render(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![Frame::new(pixels)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba};

    fn encoded(width: u32, height: u32, color: [u8; 4], format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(vec![]);
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(width, height, Rgba(color)))
            .write_to(&mut bytes, format)
            .unwrap();
        bytes.into_inner()
    }

    fn cover() -> Cover {
        Cover {
            image: render(RgbaImage::new(1, 1)),
            titled: true,
        }
    }

    #[test]
    fn hero_art_fills_the_tile_and_a_logo_marks_it_titled() {
        let art = Art {
            hero: Some(encoded(1920, 620, [10, 20, 30, 255], ImageFormat::Png)),
            logo: Some(encoded(600, 200, [250, 250, 250, 255], ImageFormat::Png)),
            flat: None,
        };
        let cover = compose(&art).unwrap();
        assert!(cover.titled);
        let size = cover.image.size(0);
        assert_eq!((size.width.0, size.height.0), (640, 384));
        let pixels = cover.image.as_bytes(0).unwrap();
        assert_eq!(&pixels[..4], &[30, 20, 10, 255]);
        let center = ((192 * 640 + 320) * 4) as usize;
        assert_eq!(&pixels[center..center + 4], &[250, 250, 250, 255]);
        let untitled = compose(&Art { logo: None, ..art }).unwrap();
        assert!(!untitled.titled);
    }

    #[test]
    fn flat_capsule_is_framed_whole_and_missing_art_yields_nothing() {
        let art = Art {
            flat: Some(encoded(460, 215, [200, 100, 50, 255], ImageFormat::Png)),
            ..Art::default()
        };
        let cover = compose(&art).unwrap();
        assert!(cover.titled);
        assert!(compose(&Art::default()).is_none());
        assert!(
            compose(&Art {
                hero: Some(b"not an image".to_vec()),
                ..Art::default()
            })
            .is_none()
        );
    }

    #[test]
    fn local_lookup_reads_hashed_and_legacy_cache_layouts() {
        let root = env::temp_dir().join(format!("sam-covers-{}", std::process::id()));
        let cache = root.join("appcache/librarycache");
        fs::create_dir_all(cache.join("7/abc123")).unwrap();
        fs::write(cache.join("7/abc123/library_hero.jpg"), b"hero").unwrap();
        fs::write(cache.join("7/logo.png"), b"logo").unwrap();
        fs::write(cache.join("9_header.jpg"), b"header").unwrap();
        let hashed = local_art(&root, 7);
        assert_eq!(hashed.hero.as_deref(), Some(&b"hero"[..]));
        assert_eq!(hashed.logo.as_deref(), Some(&b"logo"[..]));
        let legacy = local_art(&root, 9);
        assert!(legacy.hero.is_none());
        assert_eq!(legacy.flat.as_deref(), Some(&b"header"[..]));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn newest_requests_run_first_within_the_job_limit() {
        let mut covers = Covers::default();
        for id in 1..=6 {
            assert!(matches!(covers.view(id), View::Pending));
        }
        let jobs = covers.start(|id| id != 5);
        assert_eq!(
            jobs.iter().map(|job| job.0).collect::<Vec<_>>(),
            [6, 4, 3, 2]
        );
        assert!(covers.start(|_| true).is_empty());
        covers.finish(6, Source::Local, Outcome::Ready(cover()));
        assert_eq!(covers.start(|_| true), [(1, Source::Local)]);
        assert!(matches!(covers.view(6), View::Ready(_)));
        assert!(matches!(covers.view(5), View::Pending));
    }

    #[test]
    fn missing_local_art_falls_back_to_remote_until_offline() {
        let mut covers = Covers::default();
        for id in [1, 2, 3] {
            covers.view(id);
        }
        covers.start(|_| true);
        for id in [1, 2, 3] {
            covers.finish(id, Source::Local, Outcome::Missing);
        }
        assert_eq!(
            covers.start(|_| true),
            [(3, Source::Remote), (2, Source::Remote)]
        );
        covers.finish(3, Source::Remote, Outcome::Offline);
        assert!(matches!(covers.view(3), View::Missing));
        assert!(matches!(covers.view(1), View::Missing));
        covers.finish(2, Source::Remote, Outcome::Missing);
        assert!(matches!(covers.view(2), View::Missing));
        covers.view(4);
        covers.start(|_| true);
        covers.finish(4, Source::Local, Outcome::Missing);
        assert!(matches!(covers.view(4), View::Missing));
    }

    #[test]
    fn least_recently_shown_covers_are_released_beyond_the_budget() {
        let mut covers = Covers::default();
        let mut released = 0;
        for id in 0..(KEEP as u32 + 3) {
            covers.view(id);
            covers.start(|_| true);
            covers.view(0);
            released += covers
                .finish(id, Source::Local, Outcome::Ready(cover()))
                .len();
        }
        assert_eq!(released, 3);
        assert!(matches!(covers.view(0), View::Ready(_)));
        assert!(matches!(covers.view(1), View::Pending));
    }

    #[test]
    fn a_screen_full_of_tiles_widens_the_budget_so_visible_covers_stay() {
        let mut covers = Covers::default();
        covers.fit_screen(KEEP);
        let mut released = 0;
        for id in 0..(KEEP as u32 * 2 + 1) {
            covers.view(id);
            covers.start(|_| true);
            released += covers
                .finish(id, Source::Local, Outcome::Ready(cover()))
                .len();
        }
        assert_eq!(released, 1);
        assert!(matches!(covers.view(1), View::Ready(_)));
    }

    #[test]
    fn preloaded_covers_show_at_once_without_replacing_shown_ones() {
        let mut covers = Covers::default();
        covers.reset(Some(PathBuf::from("steam")), vec![]);
        covers.view(1);
        covers.start(|_| true);
        covers.finish(1, Source::Local, Outcome::Ready(cover()));
        let stale = covers.reset(
            Some(PathBuf::from("steam")),
            vec![(2, cover()), (3, cover())],
        );
        assert!(stale.is_empty());
        assert!(matches!(covers.view(1), View::Ready(_)));
        assert!(matches!(covers.view(2), View::Ready(_)));
        assert!(covers.start(|_| true).is_empty());
        covers.view(4);
        let stale = covers.reset(
            Some(PathBuf::from("steam")),
            vec![(2, cover()), (4, cover())],
        );
        assert_eq!(stale.len(), 1);
        assert!(matches!(covers.view(4), View::Ready(_)));
        assert!(covers.start(|_| true).is_empty());
    }

    #[test]
    fn reset_keeps_covers_for_the_same_root_and_retries_missing_art() {
        let mut covers = Covers::default();
        assert!(
            covers
                .reset(Some(PathBuf::from("steam")), vec![])
                .is_empty()
        );
        covers.view(1);
        covers.view(2);
        covers.start(|_| true);
        covers.finish(2, Source::Local, Outcome::Ready(cover()));
        covers.finish(1, Source::Local, Outcome::Offline);
        assert!(
            covers
                .reset(Some(PathBuf::from("steam")), vec![])
                .is_empty()
        );
        assert!(matches!(covers.view(2), View::Ready(_)));
        assert!(matches!(covers.view(1), View::Pending));
        assert_eq!(covers.reset(Some(PathBuf::from("other")), vec![]).len(), 1);
    }
}
