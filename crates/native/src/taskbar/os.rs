//! The count on the real taskbar: `ITaskbarList3::SetOverlayIcon`.
//!
//! **Threads.** The call goes to Explorer and waits for it, so it is not made on the interface's
//! thread: [`OsTaskbar`] sends the count to one worker thread, which makes the calls in the order
//! they were asked for and skips the ones a newer count overtook. The worker enters a COM
//! apartment for one update and leaves it after ([`Apartment`]); no COM object outlives the update
//! or crosses a thread, and no apartment sits on a thread that is asleep.
//!
//! **Icons.** Explorer keeps a copy; ours is destroyed when the call returned ([`Icon`]).
//!
//! **Explorer.** A taskbar button takes an overlay only once it exists, and a restarted Explorer
//! has forgotten it: Windows says `TaskbarButtonCreated` to the window each time, which a window
//! subclass hears ([`listen`]) and the worker answers by showing the count again. So does a changed
//! scale: Explorer says `TaskbarCreated` once its taskbar has the new one (and `WM_DISPLAYCHANGE`
//! comes with a changed screen). GPUI has no hook for a window's own messages.

use std::ffi::c_void;
use std::sync::mpsc::{Receiver, Sender, channel};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateIcon, DestroyIcon, FindWindowW, HICON, MSGFLT_ALLOW,
    RegisterWindowMessageW, WM_DISPLAYCHANGE, WM_NCDESTROY,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::icon::{self, Badge};
use super::{Taskbar, description, label};

/// What the worker is told.
enum Message {
    /// Show this count.
    Show(usize),
    /// The taskbar button is new: show the last count again.
    Again,
}

/// The Windows taskbar. Lives on the interface's thread; the work is the worker's.
pub struct OsTaskbar {
    worker: Sender<Message>,
}

impl OsTaskbar {
    /// The taskbar button of `window` (call on the window's own thread). `None` when the window
    /// has no Win32 handle or the worker could not start.
    pub fn new(window: &gpui_kit::Window) -> Option<Self> {
        let RawWindowHandle::Win32(win32) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // An `HWND` is a pointer to Rust and may not cross threads; the number may.
        let handle = win32.hwnd.get();
        let (worker, messages) = channel();
        std::thread::Builder::new()
            .name("athena-taskbar".into())
            .spawn(move || {
                work(&messages, |count| {
                    if let Err(error) = set_overlay(hwnd(handle), count) {
                        tracing::warn!("could not show the count on the taskbar: {error}");
                    }
                });
            })
            .map_err(|error| tracing::warn!("no count on the taskbar: {error}"))
            .ok()?;
        listen(hwnd(handle), worker.clone());
        Some(Self { worker })
    }
}

impl Taskbar for OsTaskbar {
    fn show(&self, count: usize) {
        let _ = self.worker.send(Message::Show(count));
    }
}

fn hwnd(handle: isize) -> HWND {
    HWND(handle as *mut c_void)
}

/// The worker: until every sender is gone, applies what is asked with `apply`, the newest count
/// only when several wait.
fn work(messages: &Receiver<Message>, mut apply: impl FnMut(usize)) {
    let mut shown = 0;
    while let Ok(first) = messages.recv() {
        let (mut wanted, mut again) = (shown, false);
        for message in std::iter::once(first).chain(messages.try_iter()) {
            match message {
                Message::Show(count) => wanted = count,
                Message::Again => again = true,
            }
        }
        // A new button has no badge to take away.
        if wanted != shown || (again && wanted > 0) {
            shown = wanted;
            apply(wanted);
        }
    }
}

/// A COM apartment entered on this thread, left on drop.
struct Apartment;

impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        // SAFETY: paired with the `CoUninitialize` of the drop, on this thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: only made by `enter`, whose `CoInitializeEx` succeeded on this thread.
        unsafe { CoUninitialize() };
    }
}

/// An icon of ours, destroyed on drop.
struct Icon(HICON);

impl Icon {
    fn new(badge: &Badge) -> windows::core::Result<Self> {
        let size = badge.size as usize;
        // The colours as Windows wants them (BGRA), and the old one-bit mask: a set bit is a clear
        // pixel, each row padded to 16 bits. Windows goes by the alpha, others by the mask.
        let mut colours = badge.rgba.clone();
        let stride = size.div_ceil(16) * 2;
        let mut mask = vec![0u8; stride * size];
        for (i, pixel) in colours.chunks_exact_mut(4).enumerate() {
            pixel.swap(0, 2);
            if pixel[3] == 0 {
                mask[i / size * stride + i % size / 8] |= 0x80 >> (i % size % 8);
            }
        }
        // SAFETY: both buffers hold `size` rows of the stated depth; Windows copies them.
        let icon = unsafe {
            CreateIcon(
                None,
                size as i32,
                size as i32,
                1,
                32,
                mask.as_ptr(),
                colours.as_ptr(),
            )
        }?;
        Ok(Self(icon))
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: the icon is ours, made by `CreateIcon`, and nothing else holds it.
        unsafe {
            let _ = DestroyIcon(self.0);
        }
    }
}

/// The scale the taskbar is drawn at; the window's own when there is no taskbar to ask.
fn taskbar_dpi(window: HWND) -> u32 {
    // SAFETY: plain queries; a window that is gone answers 0.
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null())
            .map(|taskbar| GetDpiForWindow(taskbar))
            .unwrap_or(0);
        if taskbar > 0 {
            taskbar
        } else {
            GetDpiForWindow(window)
        }
    }
}

/// Puts the badge for `count` on `window`'s taskbar button, or takes it away.
fn set_overlay(window: HWND, count: usize) -> windows::core::Result<()> {
    // Dropped in the opposite order: the icon and the COM object go before the apartment.
    let _apartment = Apartment::enter()?;
    // SAFETY: COM is initialised on this thread, and the object is used and released on it.
    let taskbar: ITaskbarList3 =
        unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }?;
    let icon = label(count)
        .and_then(|label| icon::draw(label, icon::size_for(taskbar_dpi(window))))
        .map(|badge| Icon::new(&badge))
        .transpose()?;
    let text = HSTRING::from(description(count));
    // SAFETY: the icon and the text live until the call returned.
    unsafe {
        taskbar.HrInit()?;
        taskbar.SetOverlayIcon(window, icon.as_ref().map_or(HICON::default(), |i| i.0), &text)
    }
}

/// What the window subclass knows: the numbers Windows gave the taskbar's messages, and the worker.
struct Listener {
    /// `TaskbarButtonCreated`, to a window whose button is new.
    button: u32,
    /// `TaskbarCreated`, to every window: a new taskbar, or the main screen has another scale.
    taskbar: u32,
    worker: Sender<Message>,
}

/// Our subclass's id on the window.
const SUBCLASS: usize = 0x4154;

/// Hears when the window's taskbar button is made (again), until the window is destroyed.
fn listen(window: HWND, worker: Sender<Message>) {
    // SAFETY: called on the window's thread. The listener is handed to the subclass, which frees
    // it at `WM_NCDESTROY`, or freed here when there is no subclass.
    unsafe {
        let button = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
        let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
        // Explorer's messages reach the window of an Athena started as administrator only so.
        for message in [button, taskbar] {
            let _ = ChangeWindowMessageFilterEx(window, message, MSGFLT_ALLOW, None);
        }
        let listener = Box::into_raw(Box::new(Listener {
            button,
            taskbar,
            worker,
        }));
        if !SetWindowSubclass(window, Some(heard), SUBCLASS, listener as usize).as_bool() {
            tracing::warn!("the taskbar count will not come back when Explorer restarts");
            drop(Box::from_raw(listener));
        }
    }
}

unsafe extern "system" fn heard(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    listener: usize,
) -> LRESULT {
    let listener = listener as *mut Listener;
    // SAFETY: `listener` is the box of `listen`: valid until `WM_NCDESTROY`, the last message of a
    // window, where the subclass is removed before the box is freed. All on the window's thread.
    unsafe {
        if [(*listener).button, (*listener).taskbar, WM_DISPLAYCHANGE].contains(&message) {
            let _ = (*listener).worker.send(Message::Again);
        } else if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(heard), SUBCLASS);
            drop(Box::from_raw(listener));
        }
        DefSubclassProc(window, message, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits,
        ReleaseDC,
    };
    use windows::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetIconInfo, ICONINFO, SendMessageW, WS_OVERLAPPED,
    };

    /// A window of ours that is never shown (so it has no taskbar button).
    fn hidden_window() -> HWND {
        // SAFETY: a system class, no parent, no parameter.
        unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("athena test"),
                WS_OVERLAPPED,
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap()
    }

    #[test]
    fn the_window_hears_its_new_button_and_lets_go_when_it_is_destroyed() {
        let window = hidden_window();
        let (worker, messages) = channel();
        listen(window, worker);
        // SAFETY: our own window, on its thread.
        unsafe {
            for name in [w!("TaskbarButtonCreated"), w!("TaskbarCreated")] {
                SendMessageW(window, RegisterWindowMessageW(name), None, None);
                assert!(matches!(messages.try_recv(), Ok(Message::Again)));
            }
            assert!(messages.try_recv().is_err());
            DestroyWindow(window).unwrap();
        }
        let gone = messages.try_recv();
        assert!(
            matches!(gone, Err(std::sync::mpsc::TryRecvError::Disconnected)),
            "the listener is freed with the window"
        );
    }

    /// The real COM calls, on a window without a taskbar button: nothing is seen. Needs Explorer.
    #[test]
    #[ignore = "talks to the running Explorer"]
    fn the_calls_go_through() {
        let window = hidden_window();
        for count in [3, 12, 0] {
            set_overlay(window, count).unwrap();
        }
        // SAFETY: our own window, on its thread.
        unsafe { DestroyWindow(window) }.unwrap();
    }

    /// What the worker applied of messages that were all waiting for it.
    fn applied(waiting: Vec<Message>) -> Vec<usize> {
        let (sender, messages) = channel();
        for message in waiting {
            sender.send(message).unwrap();
        }
        drop(sender);
        let mut seen = Vec::new();
        work(&messages, |count| seen.push(count));
        seen
    }

    #[test]
    fn the_worker_shows_the_newest_count_and_only_when_it_changed() {
        use Message::{Again, Show};
        assert_eq!(applied(vec![Show(1), Show(2), Show(3)]), [3]);
        assert_eq!(applied(vec![Show(2), Again]), [2]);
        assert!(applied(vec![Show(2), Show(0)]).is_empty(), "nothing was shown yet");
        assert!(applied(vec![Again]).is_empty(), "nothing to show again");
    }

    #[test]
    fn a_new_taskbar_button_gets_the_count_again() {
        let (sender, messages) = channel();
        sender.send(Message::Show(2)).unwrap();
        // Each step is sent once the one before was applied.
        let mut steps = vec![Message::Show(0), Message::Again].into_iter();
        let mut sender = Some(sender);
        let mut seen = Vec::new();
        work(&messages, |count| {
            seen.push(count);
            match steps.next_back() {
                Some(step) => sender.as_ref().unwrap().send(step).unwrap(),
                None => sender = None,
            }
        });
        assert_eq!(seen, [2, 2, 0], "shown, shown again by Explorer's restart, taken away");
    }

    /// The icon Windows holds has our pixels (blue and red not swapped, the right way up).
    #[test]
    fn the_icon_has_the_badges_pixels() {
        let badge = icon::draw("9+", 24).unwrap();
        let icon = Icon::new(&badge).unwrap();
        let mut pixels = vec![0u8; badge.rgba.len()];
        // SAFETY: the bitmaps `GetIconInfo` makes are deleted, the screen's context released, and
        // `pixels` holds the 24 rows of 32 bits asked for.
        unsafe {
            let mut info = ICONINFO::default();
            GetIconInfo(icon.0, &mut info).unwrap();
            let mut format = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 24,
                    biHeight: -24,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(None);
            let rows = GetDIBits(
                screen,
                info.hbmColor,
                0,
                24,
                Some(pixels.as_mut_ptr().cast()),
                &mut format,
                DIB_RGB_COLORS,
            );
            ReleaseDC(None, screen);
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
            assert_eq!(rows, 24);
        }
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.swap(0, 2);
        }
        assert!(pixels == badge.rgba, "the icon's pixels are not the badge's");
    }

    #[test]
    fn icons_are_freed() {
        // SAFETY: a query on this process.
        let held = |kind| unsafe { GetGuiResources(GetCurrentProcess(), kind) };
        let badge = icon::draw("1", 16).unwrap();
        let before = (held(GR_USEROBJECTS), held(GR_GDIOBJECTS));
        for _ in 0..1000 {
            Icon::new(&badge).unwrap();
        }
        let after = (held(GR_USEROBJECTS), held(GR_GDIOBJECTS));
        // Other tests of this process hold a few of their own meanwhile.
        assert!(after.0 < before.0 + 500, "{before:?} {after:?}");
        assert!(after.1 < before.1 + 500, "{before:?} {after:?}");
    }
}
