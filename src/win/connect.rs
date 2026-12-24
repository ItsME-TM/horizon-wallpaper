//! The "Connect your apps" window: an address and a key for each app.
use super::{settings, wide};
use horizon::feed::{clean_address, clean_key};
use std::cell::Cell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::EM_SETCUEBANNER;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const APPS: [(&str, &str); 2] = [("StockPulse", settings::STOCKPULSE), ("Flow State", settings::FLOW_STATE)];
const FIRST_FIELD: i32 = 100; // address and key of each app, in order

thread_local! {
    static SAVED: Cell<bool> = const { Cell::new(false) };
    static OPEN: Cell<bool> = const { Cell::new(false) };
}

unsafe fn typed(window: HWND, field: i32) -> String {
    let control = GetDlgItem(window, field);
    let mut text = vec![0u16; GetWindowTextLengthW(control).max(0) as usize + 1];
    let length = GetWindowTextW(control, text.as_mut_ptr(), text.len() as i32).max(0) as usize;
    String::from_utf16_lossy(&text[..length]).trim().to_string()
}

/// Checks both apps before saving either. An empty address disconnects that app; an empty key keeps the saved one.
unsafe fn save(window: HWND) -> Result<(), String> {
    let mut changes = Vec::new();
    for (i, (name, target)) in APPS.iter().enumerate() {
        let (address, key) = (typed(window, FIRST_FIELD + 2 * i as i32), typed(window, FIRST_FIELD + 2 * i as i32 + 1));
        if address.is_empty() {
            if !key.is_empty() {
                return Err(format!("{name}: add its address too."));
            }
            changes.push((*target, None));
            continue;
        }
        let address = clean_address(&address).map_err(|why| format!("{name}: {why}."))?;
        let key = if key.is_empty() {
            let old = settings::load(target).ok_or(format!("{name}: paste its key."))?;
            if old.address != address {
                return Err(format!("{name}: the address changed, so paste its key again.")); // never send a key somewhere new
            }
            old.key
        } else {
            clean_key(&key).map_err(|why| format!("{name}: {why}."))?
        };
        changes.push((*target, Some(settings::Connection { address, key })));
    }
    for (target, connection) in changes {
        match connection {
            Some(connection) if !settings::save(target, &connection) => return Err("Windows couldn't save the key.".into()),
            Some(_) => {}
            None => settings::remove(target),
        }
    }
    Ok(())
}

pub unsafe extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if (wparam & 0xffff) as i32 == IDOK => match save(window) {
            Ok(()) => {
                SAVED.with(|saved| saved.set(true));
                DestroyWindow(window);
            }
            Err(why) => {
                MessageBoxW(window, wide(&why).as_ptr(), wide("Horizon").as_ptr(), MB_OK | MB_ICONINFORMATION);
            }
        },
        WM_COMMAND if (wparam & 0xffff) as i32 == IDCANCEL => {
            DestroyWindow(window);
        }
        WM_DESTROY => OPEN.with(|open| open.set(false)),
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    0
}

/// Shows the window and waits. True when something was saved.
pub fn ask(owner: HWND) -> bool {
    if OPEN.with(|open| open.replace(true)) {
        return false;
    }
    SAVED.with(|saved| saved.set(false));
    unsafe {
        let dpi = GetDpiForSystem().max(96) as i32;
        let px = |units: i32| units * dpi / 96;
        let instance = GetModuleHandleW(null());
        let mut frame = RECT { left: 0, top: 0, right: px(480), bottom: px(356) };
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        AdjustWindowRectEx(&mut frame, style, 0, WS_EX_DLGMODALFRAME);
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let (x, y) = ((GetSystemMetrics(SM_CXSCREEN) - width) / 2, (GetSystemMetrics(SM_CYSCREEN) - height) / 3);
        let window = CreateWindowExW(WS_EX_DLGMODALFRAME, wide("HorizonConnect").as_ptr(), wide("Connect your apps").as_ptr(), style, x, y, width, height, owner, null_mut(), instance, null());
        if window.is_null() {
            OPEN.with(|open| open.set(false));
            return false;
        }
        let font = CreateFontW(-px(14), 0, 0, 0, FW_NORMAL as i32, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide("Segoe UI").as_ptr());
        let bold = CreateFontW(-px(16), 0, 0, 0, FW_SEMIBOLD as i32, 0, 0, 0, DEFAULT_CHARSET as _, 0, 0, CLEARTYPE_QUALITY as _, 0, wide("Segoe UI").as_ptr());
        let add = |class: &str, text: &str, extra: u32, look: u32, id: i32, at: (i32, i32, i32, i32), font: HFONT| {
            let control = CreateWindowExW(look, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | extra, px(at.0), px(at.1), px(at.2), px(at.3), window, id as usize as HMENU, instance, null());
            SendMessageW(control, WM_SETFONT, font as usize, 1);
            control
        };
        for (i, (name, target)) in APPS.iter().enumerate() {
            let (top, id) = (20 + 128 * i as i32, FIRST_FIELD + 2 * i as i32);
            let saved = settings::load(target);
            add("STATIC", name, 0, 0, -1, (24, top, 430, 24), bold);
            add("STATIC", "Address", 0, 0, -1, (24, top + 35, 70, 22), font);
            let address = add("EDIT", saved.as_ref().map_or("", |s| &s.address), WS_TABSTOP | ES_AUTOHSCROLL as u32, WS_EX_CLIENTEDGE, id, (100, top + 31, 356, 28), font);
            SendMessageW(address, EM_SETCUEBANNER, 1, wide("https://your-app.vercel.app").as_ptr() as LPARAM);
            add("STATIC", "Key", 0, 0, -1, (24, top + 73, 70, 22), font);
            let key = add("EDIT", "", WS_TABSTOP | (ES_AUTOHSCROLL | ES_PASSWORD) as u32, WS_EX_CLIENTEDGE, id + 1, (100, top + 69, 356, 28), font);
            let hint = if saved.is_some() { "Saved. Leave empty to keep it" } else { "Paste the key" };
            SendMessageW(key, EM_SETCUEBANNER, 1, wide(hint).as_ptr() as LPARAM);
        }
        add("STATIC", "Keys stay on this PC, in Windows Credential Manager.", 0, 0, -1, (24, 278, 432, 22), font);
        add("BUTTON", "Save", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, IDOK, (252, 308, 98, 32), font);
        add("BUTTON", "Cancel", WS_TABSTOP, 0, IDCANCEL, (358, 308, 98, 32), font);

        EnableWindow(owner, 0);
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(GetDlgItem(window, FIRST_FIELD));
        let mut message = std::mem::zeroed();
        while OPEN.with(Cell::get) {
            if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0); // the app is closing: let the main loop see it too
                break;
            }
            if IsDialogMessageW(window, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        EnableWindow(owner, 1);
        DeleteObject(font);
        DeleteObject(bold);
    }
    SAVED.with(Cell::get)
}
