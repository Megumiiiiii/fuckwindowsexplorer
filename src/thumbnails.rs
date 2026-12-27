use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const MAX_CACHE_ENTRIES: usize = 150;
const MAX_IN_FLIGHT: usize = 32;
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

pub struct ThumbnailManager {
    textures: HashMap<PathBuf, TextureHandle>,
    lru_order: VecDeque<PathBuf>,
    in_flight: HashSet<PathBuf>,
    failed: HashSet<PathBuf>,
    req_tx: Sender<(PathBuf, u32, egui::Context)>,
    res_rx: Receiver<(PathBuf, Option<ColorImage>)>,
}

impl ThumbnailManager {
    pub fn new() -> Self {
        let (req_tx, req_rx) = mpsc::channel::<(PathBuf, u32, egui::Context)>();
        let (res_tx, res_rx) = mpsc::channel::<(PathBuf, Option<ColorImage>)>();
        let shared_rx = Arc::new(Mutex::new(req_rx));

        for _ in 0..2 {
            let rx = Arc::clone(&shared_rx);
            let tx = res_tx.clone();
            std::thread::spawn(move || {
                #[cfg(target_os = "windows")]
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
                    let Ok((path, max_size, ctx)) = job else { break };
                    let decoded = decode_thumbnail(&path, max_size);
                    let _ = tx.send((path, decoded));
                    ctx.request_repaint();
                }

                #[cfg(target_os = "windows")]
                unsafe {
                    windows::Win32::System::Com::CoUninitialize();
                }
            });
        }

        Self {
            textures: HashMap::new(),
            lru_order: VecDeque::new(),
            in_flight: HashSet::new(),
            failed: HashSet::new(),
            req_tx,
            res_rx,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((path, maybe_img)) = self.res_rx.try_recv() {
            self.in_flight.remove(&path);
            match maybe_img {
                Some(img) => {
                    let handle = ctx.load_texture(
                        path.to_string_lossy().as_ref(),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.textures.insert(path.clone(), handle);
                    self.lru_order.retain(|p| p != &path);
                    self.lru_order.push_back(path);

                    while self.textures.len() > MAX_CACHE_ENTRIES {
                        if let Some(oldest) = self.lru_order.pop_front() {
                            self.textures.remove(&oldest);
                        } else {
                            break;
                        }
                    }
                }
                None => {
                    self.failed.insert(path);
                }
            }
        }
    }

    pub fn request_or_get(
        &mut self,
        path: &Path,
        max_size: u32,
        ctx: &egui::Context,
    ) -> Option<&TextureHandle> {
        if self.textures.contains_key(path) {
            return self.textures.get(path);
        }
        if !self.in_flight.contains(path)
            && !self.failed.contains(path)
            && self.in_flight.len() < MAX_IN_FLIGHT
        {
            let pb = path.to_path_buf();
            self.in_flight.insert(pb.clone());
            let _ = self.req_tx.send((pb, max_size, ctx.clone()));
        }
        None
    }
}

#[cfg(target_os = "windows")]
fn decode_shell_thumbnail(path: &Path, max_size: u32) -> Option<ColorImage> {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK,
        SIIGBF_THUMBNAILONLY,
    };

    unsafe {
        let wide = HSTRING::from(path.as_os_str());
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&wide, None).ok()?;
        let sz = SIZE {
            cx: max_size as i32,
            cy: max_size as i32,
        };
        let hbitmap = factory
            .GetImage(sz, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK)
            .ok()?;

        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            hbitmap,
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut bmp as *mut _ as *mut _),
        );
        if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 {
            let _ = DeleteObject(hbitmap);
            return None;
        }

        let width = bmp.bmWidth as usize;
        let height = bmp.bmHeight as usize;
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32), // top-down DIB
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
        let _ = DeleteObject(hbitmap);

        if lines == 0 {
            return None;
        }

        // Convert BGRA -> RGBA and handle video thumbnails that leave alpha == 0
        let all_zero_alpha = buf.chunks_exact(4).all(|px| px[3] == 0);
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            if all_zero_alpha {
                px[3] = 255;
            }
        }

        Some(ColorImage::from_rgba_unmultiplied([width, height], &buf))
    }
}

fn decode_thumbnail(path: &Path, max_size: u32) -> Option<ColorImage> {
    #[cfg(target_os = "windows")]
    {
        if let Some(img) = decode_shell_thumbnail(path, max_size) {
            return Some(img);
        }
    }

    let ext = path.extension()?.to_string_lossy().to_lowercase();
    if !is_image_ext(&ext) {
        return None;
    }
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let img = image::open(path).ok()?;
    let thumb = img.thumbnail(max_size, max_size);
    let rgba = thumb.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}
