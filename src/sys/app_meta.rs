use std::{collections::HashMap, path::Path, sync::Arc};

use gpui::RenderImage;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, SIZE},
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
            DeleteObject, GetDIBits, HBITMAP,
        },
        Storage::{
            FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
            Packaging::Appx::GetApplicationUserModelId,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree},
            Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
        UI::{
            Shell::{
                IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SHDefExtractIconW,
                SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY,
            },
            WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
        },
    },
    core::{Interface, PCWSTR, PWSTR},
};

use crate::util::to_wide;

#[derive(Clone)]
pub struct AppMeta {
    pub display_name: String,
    pub publisher: Option<String>,
    pub icon: Option<Arc<RenderImage>>,
}

#[derive(Clone, Default)]
pub struct MetaCache {
    entries: HashMap<String, AppMeta>,
}

impl MetaCache {
    pub fn get_or_resolve(&mut self, image_path: &str, fallback_exe: &str) -> AppMeta {
        self.get_or_resolve_packaged(image_path, fallback_exe, None)
    }

    pub fn get_or_resolve_for_pid(
        &mut self,
        pid: u32,
        image_path: &str,
        fallback_exe: &str,
    ) -> AppMeta {
        let aumid = query_aumid_for_pid(pid);
        self.get_or_resolve_packaged(image_path, fallback_exe, aumid.as_deref())
    }

    pub fn get_or_resolve_packaged(
        &mut self,
        image_path: &str,
        fallback_exe: &str,
        aumid: Option<&str>,
    ) -> AppMeta {
        let key = match aumid {
            Some(id) if !id.is_empty() => {
                format!("{}|{}", image_path.to_ascii_lowercase(), id.to_ascii_lowercase())
            }
            _ => image_path.to_ascii_lowercase(),
        };
        if let Some(meta) = self.entries.get(&key) {
            return meta.clone();
        }

        let meta = if image_path.is_empty() && aumid.is_none() {
            AppMeta { display_name: fallback_exe.to_owned(), publisher: None, icon: None }
        } else {
            let shell_meta = aumid.and_then(|id| resolve_apps_folder_meta(id, 32));
            let ver = if image_path.is_empty() {
                VersionStrings { file_description: None, company_name: None }
            } else {
                read_version_strings(image_path)
            };

            let display_name = shell_meta
                .as_ref()
                .and_then(|(name, _)| name.clone())
                .or(ver.file_description)
                .unwrap_or_else(|| fallback_exe.to_owned());

            let publisher = ver.company_name.or_else(|| {
                (aumid.is_some() && !image_path.is_empty())
                    .then(|| read_packaged_publisher(image_path))
                    .flatten()
            });

            let icon = shell_meta.and_then(|(_, img)| img).or_else(|| {
                (!image_path.is_empty()).then(|| extract_icon_image(image_path, 32))?
            });

            AppMeta { display_name, publisher, icon }
        };

        self.entries.insert(key, meta.clone());
        meta
    }
}

pub fn query_aumid_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let aumid = query_aumid(handle);
    unsafe {
        let _ = CloseHandle(handle);
    }
    aumid
}

pub fn query_aumid(handle: HANDLE) -> Option<String> {
    let mut len = 0u32;
    let _ = unsafe { GetApplicationUserModelId(handle, &mut len, Some(PWSTR::null())) };
    if len == 0 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let _ =
        unsafe { GetApplicationUserModelId(handle, &mut len, Some(PWSTR(buf.as_mut_ptr()))) }.ok();
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..end]).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

fn resolve_apps_folder_meta(
    aumid: &str,
    size_px: i32,
) -> Option<(Option<String>, Option<Arc<RenderImage>>)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let parsing = to_wide(&format!(r"shell:AppsFolder\{aumid}"));
        let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(parsing.as_ptr()), None).ok()?;

        let display_name = item
            .GetDisplayName(SIGDN_NORMALDISPLAY)
            .ok()
            .and_then(|pw| {
                let s = pw.to_string().ok();
                CoTaskMemFree(Some(pw.0.cast()));
                s
            })
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty());

        let icon = item
            .cast::<IShellItemImageFactory>()
            .ok()
            .and_then(|f| f.GetImage(SIZE { cx: size_px, cy: size_px }, SIIGBF_ICONONLY).ok())
            .and_then(|hbmp| hbitmap_to_render_image(hbmp, size_px as u32));

        Some((display_name, icon))
    }
}

unsafe fn hbitmap_to_render_image(hbmp: HBITMAP, size_px: u32) -> Option<Arc<RenderImage>> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size_px as i32,
                biHeight: -(size_px as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; (size_px * size_px * 4) as usize];
        let lines = GetDIBits(
            dc,
            hbmp,
            0,
            size_px,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        let _ = DeleteObject(hbmp.into());
        if lines == 0 {
            return None;
        }
        let img = image::RgbaImage::from_raw(size_px, size_px, bgra)?;
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
    }
}

struct VersionStrings {
    file_description: Option<String>,
    company_name: Option<String>,
}

fn read_version_strings(path: &str) -> VersionStrings {
    let empty = VersionStrings { file_description: None, company_name: None };
    let wide = to_wide(path);

    unsafe {
        let mut handle = 0u32;
        let size = GetFileVersionInfoSizeW(PCWSTR(wide.as_ptr()), Some(&mut handle));
        if size == 0 {
            return empty;
        }

        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(wide.as_ptr()), Some(handle), size, buf.as_mut_ptr().cast())
            .is_err()
        {
            return empty;
        }

        let trans_query = to_wide(r"\VarFileInfo\Translation");
        let mut trans_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;

        let (lang, cp) = if VerQueryValueW(
            buf.as_ptr().cast(),
            PCWSTR(trans_query.as_ptr()),
            &mut trans_ptr,
            &mut trans_len,
        )
        .as_bool()
            && trans_len >= 4
            && !trans_ptr.is_null()
        {
            let pair = std::slice::from_raw_parts(trans_ptr as *const u16, 2);
            (pair[0], pair[1])
        } else {
            (0x0409, 0x04B0)
        };

        let prefix = format!(r"\StringFileInfo\{lang:04x}{cp:04x}");
        VersionStrings {
            file_description: query_string(&buf, &format!(r"{prefix}\FileDescription")),
            company_name: query_string(&buf, &format!(r"{prefix}\CompanyName")),
        }
    }
}

unsafe fn query_string(buf: &[u8], sub_block: &str) -> Option<String> {
    let sub_wide = to_wide(sub_block);
    let mut val_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut val_len = 0u32;
    unsafe {
        if !VerQueryValueW(
            buf.as_ptr().cast(),
            PCWSTR(sub_wide.as_ptr()),
            &mut val_ptr,
            &mut val_len,
        )
        .as_bool()
            || val_ptr.is_null()
            || val_len == 0
        {
            return None;
        }
    }

    let slice = unsafe { std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize) };
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..end]).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

fn extract_icon_image(path: &str, size_px: u32) -> Option<Arc<RenderImage>> {
    let wide = to_wide(path);
    unsafe {
        let mut large = HICON::default();
        let mut small = HICON::default();
        let packed = (size_px & 0xFFFF) | ((size_px & 0xFFFF) << 16);
        let hr = SHDefExtractIconW(
            PCWSTR(wide.as_ptr()),
            0,
            0,
            Some(&mut large),
            Some(&mut small),
            packed,
        );
        if hr.is_err() {
            return None;
        }

        let hicon = if !large.is_invalid() { large } else { small };
        let result = hicon_to_render_image(hicon, size_px);

        if !large.is_invalid() {
            let _ = DestroyIcon(large);
        }
        if !small.is_invalid() && small != large {
            let _ = DestroyIcon(small);
        }
        result
    }
}

unsafe fn hicon_to_render_image(hicon: HICON, size_px: u32) -> Option<Arc<RenderImage>> {
    if hicon.is_invalid() {
        return None;
    }

    let mut info = ICONINFO::default();
    if unsafe { GetIconInfo(hicon, &mut info).is_err() } {
        return None;
    }

    let dc = unsafe { CreateCompatibleDC(None) };
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size_px as i32,
            biHeight: -(size_px as i32), // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (size_px * size_px * 4) as usize];
    let target_bmp = if !info.hbmColor.is_invalid() { info.hbmColor } else { info.hbmMask };
    let scanlines = unsafe {
        GetDIBits(
            dc,
            target_bmp,
            0,
            size_px,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        )
    };

    // Legacy icons with zeroed alpha byte: fall back to 1-bit hbmMask.
    if scanlines > 0 && !info.hbmMask.is_invalid() && bgra.chunks_exact(4).all(|p| p[3] == 0) {
        let mut mask = vec![0u8; bgra.len()];
        let mask_lines = unsafe {
            GetDIBits(
                dc,
                info.hbmMask,
                0,
                size_px,
                Some(mask.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        };
        if mask_lines > 0 {
            for (px, m) in bgra.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                px[3] = if m[0] == 0 { 255 } else { 0 };
            }
        }
    }

    unsafe {
        let _ = DeleteDC(dc);
        if !info.hbmColor.is_invalid() {
            let _ = DeleteObject(info.hbmColor.into());
        }
        if !info.hbmMask.is_invalid() {
            let _ = DeleteObject(info.hbmMask.into());
        }
    }

    if scanlines == 0 {
        return None;
    }

    let img = image::RgbaImage::from_raw(size_px, size_px, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
}

fn read_packaged_publisher(install_path: &str) -> Option<String> {
    let manifest = Path::new(install_path).join("AppxManifest.xml");
    let xml = std::fs::read_to_string(&manifest).ok()?;
    let start = xml.find("<PublisherDisplayName>")? + "<PublisherDisplayName>".len();
    let end = xml[start..].find("</PublisherDisplayName>")? + start;
    let raw = xml[start..end].trim();
    if raw.is_empty() {
        return None;
    }
    if raw.starts_with("ms-resource:") {
        let pkg_full_name = Path::new(install_path).file_name()?.to_str()?;
        let res_path = raw.trim_start_matches("ms-resource:");
        let indirect = if res_path.starts_with("//") {
            format!("@{{{pkg_full_name}?ms-resource:{res_path}}}")
        } else {
            format!("@{{{pkg_full_name}?ms-resource://{res_path}}}")
        };
        load_indirect_string(&indirect)
    } else {
        Some(raw.to_owned())
    }
}

fn load_indirect_string(source: &str) -> Option<String> {
    use windows::Win32::UI::Shell::SHLoadIndirectString;
    let src_w = to_wide(source);
    let mut out = [0u16; 512];
    unsafe { SHLoadIndirectString(PCWSTR(src_w.as_ptr()), &mut out, None).ok()? };
    let end = out.iter().position(|&c| c == 0).unwrap_or(out.len());
    let s = String::from_utf16_lossy(&out[..end]).trim().to_owned();
    (!s.is_empty()).then_some(s)
}

pub fn file_name_from_path(path: &str, fallback: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}
