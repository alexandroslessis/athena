//! The logos of the editors [`crate::editors`] finds (CP10.8, the user's decision Q3, 2026-12-15):
//! each installed editor's own icon, read from its program, kept as a small PNG in the data folder,
//! so the "Open in" button and its menu show PyCharm's, Cursor's or Sublime Text's logo and not a
//! code glyph. Nothing is bundled and nothing is fetched.
//!
//! **Reading.** Windows only, `.exe` programs only: the program's own icon resource at
//! [`SIDE`] pixels (`PrivateExtractIconsW`, which picks the icon size nearest to the one asked
//! for from the program's resources; the shell's `SHGetFileInfo` would give 32 px, and for a
//! program without an icon it answers the generic "application" icon, which is not the editor's
//! logo), converted from the icon's bitmaps to RGBA (an icon with no alpha channel gets its
//! transparency from its mask) and written as a PNG. A shim (`code.cmd`, a JetBrains Toolbox
//! script) has no icon of its own and is not asked: the editor keeps the code glyph. Everything
//! here blocks (the Windows shell, files): call it off the interface thread
//! ([`crate::Core::editor_icon`]).
//!
//! **The cache** is `editor-icons/` in the data folder: one file per program, named from a hash
//! of its path and its modified time (`<path hash>-<mtime>.png`), so an editor that updates (its
//! program is replaced, the time changes) is read again and the old file is removed; a program
//! whose icon could not be read leaves an empty `<path hash>-<mtime>.none` so it is not tried on
//! every start. The cache is only files: no store, no schema.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use image::RgbaImage;
use sha2::{Digest as _, Sha256};

/// The cache's folder, in the data folder.
pub const DIR: &str = "editor-icons";
/// The icon's side in pixels: drawn at 16 px, so 64 stays sharp at 200% and 300% scaling.
pub const SIDE: u32 = 64;

/// How a program's icon is read: its pixels, or `None` when it has none.
pub type Reader<'a> = &'a dyn Fn(&Path) -> Option<RgbaImage>;

/// The editor program `program`'s logo as a PNG file in `data_dir`'s cache (read now when the
/// cache has no file for the program as it is now), or `None` when it has no readable icon.
pub fn icon_png(data_dir: &Path, program: &Path) -> Option<PathBuf> {
    cached_icon(data_dir, program, &read_program_icon)
}

/// [`icon_png`] with the way to read an icon given (tests pass their own).
pub fn cached_icon(data_dir: &Path, program: &Path, read: Reader) -> Option<PathBuf> {
    let (stem, folder) = (stem_of(program)?, data_dir.join(DIR));
    let png = folder.join(format!("{stem}.png"));
    if png.is_file() {
        return Some(png);
    }
    let none = folder.join(format!("{stem}.none"));
    if none.is_file() {
        return None;
    }
    let prefix = stem.split('-').next().unwrap_or_default().to_string();
    let _ = fs::create_dir_all(&folder);
    // The program changed (or was never read): what was kept for an older state goes.
    remove_older(&folder, &prefix, &stem);
    let written = read(program).and_then(|image| write_png(&png, &image));
    match written {
        Some(()) => Some(png),
        None => {
            let _ = fs::write(&none, b"");
            None
        }
    }
}

/// `<hash of the path>-<modified time>`: the cache's name for a program as it is now; `None`
/// for a program that is not there.
fn stem_of(program: &Path) -> Option<String> {
    let modified = fs::metadata(program).ok()?.modified().ok()?;
    let nanos = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    let mut hash = Sha256::new();
    hash.update(program.to_string_lossy().to_lowercase().as_bytes());
    let hash: String = hash.finalize().iter().take(8).map(|b| format!("{b:02x}")).collect();
    Some(format!("{hash}-{nanos}"))
}

/// Removes the files of `prefix`'s older states (never the PNG of the state `stem` itself: a
/// second look at the same program, the editors looked for again meanwhile, keeps what the first
/// wrote).
fn remove_older(folder: &Path, prefix: &str, stem: &str) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let keep = format!("{stem}.png");
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&format!("{prefix}-")) && name != keep {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Writes the PNG to a sibling file first and renames it, so a half-written file is never read.
fn write_png(path: &Path, image: &RgbaImage) -> Option<()> {
    if image.width() == 0 || image.height() == 0 {
        return None;
    }
    let temp = path.with_extension("png.part");
    image.save_with_format(&temp, image::ImageFormat::Png).ok()?;
    fs::rename(&temp, path).ok().or_else(|| {
        let _ = fs::remove_file(&temp);
        None
    })
}

/// A program's own icon (Windows, `.exe` only; elsewhere `None`).
pub fn read_program_icon(program: &Path) -> Option<RgbaImage> {
    let is_exe = program
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if !is_exe || !program.is_file() {
        return None;
    }
    shell::extract(program)
}

#[cfg(windows)]
mod shell {
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt as _;
    use std::path::Path;

    use image::RgbaImage;
    use windows::Win32::Graphics::Gdi::{
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DeleteObject, GetDC,
        GetDIBits, GetObjectW, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW,
    };

    /// Frees an icon and its bitmaps however the function leaves.
    struct Icon(HICON);
    impl Drop for Icon {
        fn drop(&mut self) {
            // SAFETY: the icon came from `PrivateExtractIconsW` and is destroyed once.
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }
    struct Bitmap(HBITMAP);
    impl Drop for Bitmap {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: the bitmap came from `GetIconInfo`, which hands the caller its two
                // bitmaps to delete.
                let _ = unsafe { DeleteObject(HGDIOBJ(self.0.0)) };
            }
        }
    }
    struct Screen(HDC);
    impl Drop for Screen {
        fn drop(&mut self) {
            // SAFETY: a DC from `GetDC(None)`, released once.
            unsafe { ReleaseDC(None, self.0) };
        }
    }

    pub fn extract(program: &Path) -> Option<RgbaImage> {
        let mut name = [0u16; 260];
        let wide: Vec<u16> = program.as_os_str().encode_wide().collect();
        if wide.len() >= name.len() {
            return None;
        }
        name[..wide.len()].copy_from_slice(&wide);
        let side = super::SIDE as i32;
        let mut icons = [HICON::default()];
        // SAFETY: `name` is NUL-terminated (zero-filled past the path) and `icons` has room for
        // the one icon asked for.
        let got = unsafe { PrivateExtractIconsW(&name, 0, side, side, Some(&mut icons), None, 0) };
        if got == 0 || got == u32::MAX || icons[0].is_invalid() {
            return None;
        }
        let icon = Icon(icons[0]);
        to_rgba(&icon)
    }

    fn to_rgba(icon: &Icon) -> Option<RgbaImage> {
        let mut info = ICONINFO::default();
        // SAFETY: `info` is a valid ICONINFO to fill; the bitmaps it gets are freed by `Bitmap`.
        unsafe { GetIconInfo(icon.0, &mut info) }.ok()?;
        let (color, mask) = (Bitmap(info.hbmColor), Bitmap(info.hbmMask));
        if color.0.is_invalid() {
            // A monochrome icon (no colour bitmap): not a logo worth drawing.
            return None;
        }
        let mut bitmap = BITMAP::default();
        // SAFETY: `bitmap` is a BITMAP-sized buffer for the bitmap's description.
        let wrote = unsafe {
            GetObjectW(
                HGDIOBJ(color.0.0),
                size_of::<BITMAP>() as i32,
                Some((&mut bitmap as *mut BITMAP).cast()),
            )
        };
        if wrote == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
            return None;
        }
        let (width, height) = (bitmap.bmWidth as u32, bitmap.bmHeight as u32);
        // SAFETY: the screen DC is released by `Screen`.
        let screen = Screen(unsafe { GetDC(None) });
        let mut pixels = bits(&screen, &color, width, height)?;
        if pixels.chunks_exact(4).all(|p| p[3] == 0) {
            // An icon without an alpha channel: opaque where its mask is black.
            let mask = bits(&screen, &mask, width, height)?;
            for (pixel, cut) in pixels.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                pixel[3] = if cut[0] == 0 { 255 } else { 0 };
            }
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2); // BGRA to RGBA
        }
        RgbaImage::from_raw(width, height, pixels)
    }

    /// The bitmap's pixels as top-down 32-bit BGRA.
    fn bits(screen: &Screen, bitmap: &Bitmap, width: u32, height: u32) -> Option<Vec<u8>> {
        let mut header = BITMAPINFO::default();
        header.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..BITMAPINFOHEADER::default()
        };
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        // SAFETY: `pixels` holds `height` rows of `width` 32-bit pixels, what the header asks for.
        let lines = unsafe {
            GetDIBits(
                screen.0,
                bitmap.0,
                0,
                height,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            )
        };
        (lines != 0).then_some(pixels)
    }
}

#[cfg(not(windows))]
mod shell {
    use std::path::Path;

    use image::RgbaImage;

    pub fn extract(_program: &Path) -> Option<RgbaImage> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editors::KNOWN;
    use std::cell::Cell;

    /// A one-colour square, so a PNG is told from another by its pixel.
    fn square(shade: u8) -> RgbaImage {
        RgbaImage::from_pixel(4, 4, image::Rgba([shade, 0, 0, 255]))
    }

    fn fake_program(dir: &Path, id: &str) -> PathBuf {
        let program = dir.join(id).join(format!("{id}.exe"));
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, b"MZ").unwrap();
        program
    }

    fn set_mtime(path: &Path, secs: u64) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn every_known_editor_gets_a_png_the_second_time_from_the_cache() {
        let home = athena_testdir::tempdir().unwrap();
        for (n, editor) in KNOWN.iter().enumerate() {
            let program = fake_program(home.path(), editor.id);
            let reads = Cell::new(0);
            let read = |_: &Path| {
                reads.set(reads.get() + 1);
                Some(square(n as u8))
            };
            let first = cached_icon(home.path(), &program, &read)
                .unwrap_or_else(|| panic!("{} has a logo", editor.id));
            assert_eq!(reads.get(), 1, "{}: a miss reads the program", editor.id);
            assert!(first.starts_with(home.path().join(DIR)), "kept in the data folder");
            let png = image::open(&first).unwrap().to_rgba8();
            assert_eq!(png.get_pixel(0, 0).0, [n as u8, 0, 0, 255], "{}", editor.id);
            let second = cached_icon(home.path(), &program, &read).unwrap();
            assert_eq!(second, first, "{}", editor.id);
            assert_eq!(reads.get(), 1, "{}: a hit reads nothing", editor.id);
        }
    }

    #[test]
    fn a_changed_modified_time_reads_the_program_again_and_drops_the_old_file() {
        let home = athena_testdir::tempdir().unwrap();
        let program = fake_program(home.path(), "idea");
        set_mtime(&program, 1_000_000);
        let old = cached_icon(home.path(), &program, &|_: &Path| Some(square(10))).unwrap();
        set_mtime(&program, 2_000_000);
        let new = cached_icon(home.path(), &program, &|_: &Path| Some(square(20))).unwrap();
        assert_ne!(old, new, "keyed by the modified time");
        assert!(!old.exists(), "the older state's file is removed");
        let png = image::open(&new).unwrap().to_rgba8();
        assert_eq!(png.get_pixel(0, 0).0[0], 20);
        // Going back to the old time is a new state too, read again.
        set_mtime(&program, 1_000_000);
        let back = cached_icon(home.path(), &program, &|_: &Path| Some(square(30))).unwrap();
        assert_eq!(image::open(&back).unwrap().to_rgba8().get_pixel(0, 0).0[0], 30);
    }

    #[test]
    fn two_programs_do_not_share_a_file() {
        let home = athena_testdir::tempdir().unwrap();
        let (a, b) = (fake_program(home.path(), "zed"), fake_program(home.path(), "cursor"));
        let first = cached_icon(home.path(), &a, &|_: &Path| Some(square(1))).unwrap();
        let second = cached_icon(home.path(), &b, &|_: &Path| Some(square(2))).unwrap();
        assert_ne!(first, second);
        assert!(first.exists() && second.exists(), "reading one keeps the other's");
    }

    #[test]
    fn an_icon_that_cannot_be_read_is_none_and_is_not_tried_again_until_the_program_changes() {
        let home = athena_testdir::tempdir().unwrap();
        let program = fake_program(home.path(), "sublime");
        set_mtime(&program, 1_000_000);
        let reads = Cell::new(0);
        let none = |_: &Path| {
            reads.set(reads.get() + 1);
            None
        };
        assert!(cached_icon(home.path(), &program, &none).is_none());
        assert!(cached_icon(home.path(), &program, &none).is_none());
        assert_eq!(reads.get(), 1, "a failure is remembered");
        set_mtime(&program, 2_000_000);
        assert!(cached_icon(home.path(), &program, &|_: &Path| Some(square(5))).is_some());
    }

    #[test]
    fn a_program_that_is_not_there_has_no_logo_and_leaves_nothing() {
        let home = athena_testdir::tempdir().unwrap();
        let missing = home.path().join("gone").join("gone.exe");
        assert!(cached_icon(home.path(), &missing, &|_: &Path| Some(square(1))).is_none());
        assert!(!home.path().join(DIR).exists());
    }

    #[test]
    fn a_shim_is_not_asked_for_an_icon() {
        let home = athena_testdir::tempdir().unwrap();
        let shim = home.path().join("code.cmd");
        fs::write(&shim, "@echo off").unwrap();
        assert!(read_program_icon(&shim).is_none(), "a batch file has no icon of its own");
        assert!(icon_png(home.path(), &shim).is_none());
        assert!(read_program_icon(&home.path().join("nothing.exe")).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn a_real_program_gives_its_own_icon_as_a_png() {
        let home = athena_testdir::tempdir().unwrap();
        let explorer = Path::new(&std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()))
            .join("explorer.exe");
        let png = icon_png(home.path(), &explorer).expect("explorer.exe has an icon");
        let image = image::open(&png).unwrap().to_rgba8();
        assert_eq!((image.width(), image.height()), (SIDE, SIDE));
        assert!(
            image.pixels().any(|p| p.0[3] > 0) && image.pixels().any(|p| p.0[3] == 0 || p.0[3] == 255),
            "drawn, with transparency around it"
        );
        // Not a plain grey square: the logo has colour.
        let first = image.pixels().find(|p| p.0[3] == 255).unwrap().0;
        assert!(image.pixels().any(|p| p.0[3] == 255 && p.0 != first));
    }
}
