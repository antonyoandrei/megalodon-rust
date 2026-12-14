use crate::{data, services};
use std::path::{Path, PathBuf};

pub const EMPTY_CONFIG: &str = "NUL";
pub const FOLDER_HINT: &str = "D:\\Películas";
pub const MPV_ERROR: &str =
    "Falta libmpv-2.dll. Reinstala Megalodon o usa el paquete portátil completo.";
pub const FONTS: [&str; 4] = [
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/seguisym.ttf",
    "C:/Windows/Fonts/seguisb.ttf",
    "C:/Windows/Fonts/segoeuib.ttf",
];

pub fn mpv_candidates() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        paths.push(dir.join("libmpv-2.dll"));
    }
    paths.push(Path::new(".tools/mpv/libmpv-2.dll").to_owned());
    paths
}

pub fn data_dir() -> PathBuf {
    if cfg!(feature = "dev-preview") && !cfg!(test) {
        return PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
            .join("MegalodonRust-Dev-Inicio");
    }
    std::env::var_os("MEGALODON_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
                .join("MegalodonRust")
        })
}

pub(crate) fn protect(bytes: &[u8], decrypt: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // DPAPI binds the credential to this Windows account. Output belongs to LocalAlloc.
    let ok = unsafe {
        if decrypt {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err("Windows no ha podido proteger las credenciales de esta cuenta.".into());
    }
    let result =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData.cast());
    }
    Ok(result)
}

pub fn focus_existing() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let title: Vec<u16> = crate::WINDOW_TITLE.encode_utf16().chain(Some(0)).collect();
    unsafe {
        let window = FindWindowW(std::ptr::null(), title.as_ptr());
        if !window.is_null() {
            ShowWindow(window, SW_RESTORE);
            SetForegroundWindow(window);
        }
    }
}

/// Windows' own file picker, limited to images.
pub(crate) fn pick_image() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let filter: Vec<u16> = "Imágenes (JPG, PNG, WebP)\0*.jpg;*.jpeg;*.png;*.webp\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Elige una imagen".encode_utf16().chain(Some(0)).collect();
    let mut buffer = vec![0u16; 32768];
    unsafe {
        let mut dialog: OPENFILENAMEW = std::mem::zeroed();
        dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        dialog.lpstrFilter = filter.as_ptr();
        dialog.lpstrFile = buffer.as_mut_ptr();
        dialog.nMaxFile = buffer.len() as u32;
        dialog.lpstrTitle = title.as_ptr();
        dialog.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut dialog) == 0 {
            return None;
        }
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    Some(std::path::PathBuf::from(String::from_utf16_lossy(
        &buffer[..len],
    )))
}

pub fn pick_folder() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::{System::Com::*, UI::Shell::*};
    unsafe {
        if CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32) < 0 {
            return None;
        }
        let title: Vec<u16> = "Elige la carpeta de tu biblioteca"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let info = BROWSEINFOW {
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            ..std::mem::zeroed()
        };
        let pidl = SHBrowseForFolderW(&info);
        let mut buffer = vec![0u16; 32768];
        let selected = if !pidl.is_null()
            && SHGetPathFromIDListEx(pidl, buffer.as_mut_ptr(), buffer.len() as u32, 0) != 0
        {
            let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
            Some(std::path::PathBuf::from(String::from_utf16_lossy(
                &buffer[..len],
            )))
        } else {
            None
        };
        if !pidl.is_null() {
            CoTaskMemFree(pidl.cast());
        }
        CoUninitialize();
        selected
    }
}

pub fn rclone_executable() -> Option<PathBuf> {
    if let Some(path) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.join("rclone.exe")))
        .filter(|p| p.is_file())
    {
        return Some(path);
    }
    if let Some(drive) = services::discover(&data::data_dir())
        .and_then(|s| s.drive)
        .filter(|d| d.executable.is_file())
    {
        return Some(drive.executable);
    }
    let local = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("Microsoft/WinGet/Links/rclone.exe");
    if local.is_file() {
        return Some(local);
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|p| p.join("rclone.exe"))
            .find(|p| p.is_file())
    })
}
pub fn prepare_rclone() -> Result<PathBuf, String> {
    if let Some(path) = rclone_executable() {
        return Ok(path);
    }
    services::install_package("Rclone.Rclone")?;
    rclone_executable().ok_or_else(||"No se encuentra rclone después de instalarlo. Reabre Megalodon para actualizar el entorno.".into())
}
