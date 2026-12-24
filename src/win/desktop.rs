//! Finds the layer between the wallpaper and the desktop icons, and puts a window there.
use super::wide;
use std::ptr::{null, null_mut};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// Not documented: asks the desktop to make a separate layer for its wallpaper. Wallpaper apps have used it since Windows 8.
const SPLIT_LAYERS: u32 = 0x052C;

struct Layer {
    parent: HWND,
    /// Windows 11 24H2 and later: our window goes right under this one (the icons), inside the same parent.
    icons: HWND,
}

unsafe fn child(parent: HWND, after: HWND, class: &str) -> HWND {
    FindWindowExW(parent, after, wide(class).as_ptr(), null())
}

unsafe extern "system" fn find_layer(window: HWND, found: LPARAM) -> BOOL {
    if child(window, null_mut(), "SHELLDLL_DefView").is_null() {
        return 1;
    }
    // The icons are in this window; the wallpaper's layer is the WorkerW that follows it.
    *(found as *mut HWND) = child(null_mut(), window, "WorkerW");
    0
}

unsafe fn find() -> Option<Layer> {
    let desktop = FindWindowW(wide("Progman").as_ptr(), null());
    if desktop.is_null() {
        return None;
    }
    let mut answer = 0;
    SendMessageTimeoutW(desktop, SPLIT_LAYERS, 0xD, 1, SMTO_NORMAL, 1000, &mut answer);

    let icons = child(desktop, null_mut(), "SHELLDLL_DefView");
    if GetWindowLongPtrW(desktop, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP != 0 && !icons.is_null() {
        return Some(Layer { parent: desktop, icons });
    }
    let mut layer: HWND = null_mut();
    EnumWindows(Some(find_layer), &mut layer as *mut HWND as LPARAM);
    (!layer.is_null()).then_some(Layer { parent: layer, icons: null_mut() })
}

fn main_screen() -> MONITORINFO {
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    unsafe { GetMonitorInfoW(MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY), &mut info) };
    info
}

/// The wallpaper window, behind the icons of the main screen. None while the desktop isn't ready.
pub fn attach() -> Option<HWND> {
    unsafe {
        let layer = find()?;
        // Never takes clicks or focus. Layered, because the 24H2 desktop only shows layered children.
        let look = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let class = wide("HorizonWall");
        let window = CreateWindowExW(look, class.as_ptr(), null(), WS_CHILD, 0, 0, 1, 1, layer.parent, null_mut(), GetModuleHandleW(null()), null());
        if window.is_null() {
            return None;
        }
        SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA);
        if !layer.icons.is_null() {
            SetWindowPos(window, layer.icons, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        place(window);
        ShowWindow(window, SW_SHOWNOACTIVATE);
        Some(window)
    }
}

/// Covers the main screen, also after its size or place changed.
pub fn place(window: HWND) {
    unsafe {
        let screen = main_screen().rcMonitor;
        let mut corner = POINT { x: screen.left, y: screen.top };
        ScreenToClient(GetParent(window), &mut corner);
        let (width, height) = (screen.right - screen.left, screen.bottom - screen.top);
        SetWindowPos(window, null_mut(), corner.x, corner.y, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// Removes the window; your own wallpaper was underneath all along.
pub fn detach(window: HWND) {
    unsafe {
        let parent = GetParent(window);
        DestroyWindow(window);
        if !parent.is_null() {
            RedrawWindow(parent, null(), null_mut(), RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN);
        }
    }
}

/// A maximised, borderless or full screen window in front hides the main screen's desktop.
pub fn is_covered() -> bool {
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() || IsWindowVisible(front) == 0 || IsIconic(front) != 0 {
            return false;
        }
        let mut name = [0u16; 64];
        let length = GetClassNameW(front, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        if matches!(String::from_utf16_lossy(&name[..length]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
            return false;
        }
        let mut window = std::mem::zeroed();
        if GetWindowRect(front, &mut window) == 0 {
            return false;
        }
        let area = main_screen().rcWork;
        window.left <= area.left && window.top <= area.top && window.right >= area.right && window.bottom >= area.bottom
    }
}
