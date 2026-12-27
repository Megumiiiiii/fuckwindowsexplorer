//! Background loader for real Windows shell icons and thumbnails.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const MAX_CACHE_ENTRIES: usize = 700;
const MAX_IN_FLIGHT: usize = 64;
const MAX_FILE_BYTES: u64 = 40 * 1024 * 1024;

pub fn is_image_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico"
    )
}

pub fn is_video_ext(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v"
    )
}

pub fn is_thumbnailable_ext(ext: &str) -> bool {
    is_image_ext(ext) || is_video_ext(ext) || ext.eq_ignore_ascii_case("pdf")
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    /// A path, or "*ext" for icons shared by every file of a type.
    name: String,
    px: u32,
    thumb: bool,
}

struct Job {
    key: Key,
    path: PathBuf,
    ctx: egui::Context,
}

pub struct ThumbnailManager {
    textures: HashMap<Key, TextureHandle>,
    order: VecDeque<Key>,
    in_flight: HashSet<Key>,
    failed: HashSet<Key>,
    req_tx: Sender<Job>,
    res_rx: Receiver<(Key, Option<ColorImage>)>,
}

impl ThumbnailManager {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<Job>();
        let (res_tx, res_rx) = mpsc::channel();
        let shared_rx = Arc::new(Mutex::new(req_rx));

        for _ in 0..3 {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            std::thread::spawn(move || {
                #[cfg(windows)]
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(
                        None,
                        windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                    );
                }
                loop {
                    let job = {
                        let Ok(guard) = rx.lock() else { break };
                        guard.recv()
                    };
                    let Ok(job) = job else { break };
                    let img = decode(&job.path, job.key.px, job.key.thumb);
                    let _ = tx.send((job.key, img));
                    job.ctx.request_repaint();
                }
            });
        }

        Self {
            textures: HashMap::new(),
            order: VecDeque::new(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            req_tx,
            res_rx,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.res_rx.try_recv() {
            self.in_flight.remove(&key);
            let Some(img) = img else {
                self.failed.insert(key);
                continue;
            };
            let handle = ctx.load_texture(&key.name, img, TextureOptions::LINEAR);
            self.textures.insert(key.clone(), handle);
            self.order.push_back(key);
            while self.textures.len() > MAX_CACHE_ENTRIES {
                let Some(oldest) = self.order.pop_front() else {
                    break;
                };
                self.textures.remove(&oldest);
            }
        }
    }

    /// Retry failed loads, e.g. after a folder's contents changed.
    pub fn invalidate_failed(&mut self) {
        self.failed.clear();
    }

    fn get(&mut self, key: &Key, path: &Path, ctx: &egui::Context) -> Option<&TextureHandle> {
        if !self.textures.contains_key(key)
            && !self.in_flight.contains(key)
            && !self.failed.contains(key)
            && self.in_flight.len() < MAX_IN_FLIGHT
        {
            self.in_flight.insert(key.clone());
            let _ = self.req_tx.send(Job {
                key: key.clone(),
                path: path.to_path_buf(),
                ctx: ctx.clone(),
            });
        }
        self.textures.get(key)
    }

    /// The system icon for `path` at `px` physical pixels (Windows only).
    pub fn icon(
        &mut self,
        path: &Path,
        ext: &str,
        is_dir: bool,
        px: u32,
        ctx: &egui::Context,
    ) -> Option<egui::TextureId> {
        if !cfg!(windows) {
            return None;
        }
        // These types carry their own icon; everything else shares one per type.
        let unique = is_dir || matches!(ext, "exe" | "lnk" | "ico" | "url" | "appref-ms" | "");
        let name = if unique {
            path.to_string_lossy().into_owned()
        } else {
            format!("*{ext}")
        };
        let key = Key {
            name,
            px,
            thumb: false,
        };
        self.get(&key, path, ctx).map(|t| t.id())
    }

    /// A content thumbnail with its pixel size.
    pub fn thumbnail(
        &mut self,
        path: &Path,
        px: u32,
        ctx: &egui::Context,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        let key = Key {
            name: path.to_string_lossy().into_owned(),
            px,
            thumb: true,
        };
        self.get(&key, path, ctx)
            .map(|t| (t.id(), t.resolution_vec2()))
    }
}

#[cfg(windows)]
fn decode_shell(path: &Path, size: u32, thumb: bool) -> Option<ColorImage> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
        SIIGBF_THUMBNAILONLY,
    };

    unsafe {
        let wide = HSTRING::from(path.as_os_str());
        let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&wide, None).ok()?;
        let flags = if thumb {
            SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK
        } else {
            SIIGBF_ICONONLY
        };
        let sz = SIZE {
            cx: size as i32,
            cy: size as i32,
        };
        let hbitmap = factory.GetImage(sz, flags).ok()?;

        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            hbitmap.into(),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            let _ = DeleteObject(hbitmap.into());
            return None;
        }
        let (width, height) = (bmp.bmWidth as usize, bmp.bmHeight as usize);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; width * height * 4];
        let hdc = GetDC(None);
        let lines = GetDIBits(
            hdc,
            hbitmap,
            0,
            height as u32,
            Some(buf.as_mut_ptr() as *mut _),
            &mut bi,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, hdc);
        let _ = DeleteObject(hbitmap.into());
        if lines == 0 {
            return None;
        }

        // Shell bitmaps are premultiplied BGRA; some video thumbnails leave
        // alpha at zero everywhere.
        let no_alpha = buf.chunks_exact(4).all(|px| px[3] == 0);
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            if no_alpha {
                px[3] = 255;
            }
        }
        Some(ColorImage::from_rgba_premultiplied([width, height], &buf))
    }
}

fn decode(path: &Path, size: u32, thumb: bool) -> Option<ColorImage> {
    #[cfg(windows)]
    if let Some(img) = decode_shell(path, size, thumb) {
        return Some(img);
    }
    if !thumb || !is_image_ext(path.extension()?.to_str()?) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let rgba = image::open(path).ok()?.thumbnail(size, size).to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}
