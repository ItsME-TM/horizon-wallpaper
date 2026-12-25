//! The Windows shell: a window behind the desktop icons, a tray icon, and the rules for when to do nothing.
//!
//! Work happens only when a minute passes, new numbers arrive or the screen changes. While a full screen app, a
//! game or a maximised window hides the desktop, or the display is off, nothing is drawn or downloaded.
//! Every few minutes some animals pass by; only then does a second, quick timer run, for a few seconds.
mod connect;
mod desktop;
mod settings;
mod updates;

use horizon::data::Life;
use horizon::render::Renderer;
use horizon::scene::{self, Now, View};
use horizon::wildlife::{self, Area, Dice, Kind, Visit};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use updates::Updates;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const NEW_NUMBERS: u32 = WM_APP + 1;
const TRAY: u32 = WM_APP + 2;
const TIMER: usize = 1;
const STEP_TIMER: usize = 2;
const ICON: usize = 1; // assets/horizon.rc

const MENU_AUTO: usize = 10;
const MENU_DAY: usize = 11;
const MENU_EVENING: usize = 12;
const MENU_ANIMALS: usize = 13;
const MENU_SHOW_ANIMALS: usize = 14;
const MENU_REFRESH: usize = 20;
const MENU_CONNECT: usize = 21;
const MENU_STARTUP: usize = 22;
const MENU_QUIT: usize = 30;

const DISPLAY_STATE: GUID = GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47);

/// How often to ask for new numbers.
const MARKET_OPEN_EVERY: Duration = Duration::from_secs(2 * 60);
const OTHERWISE_EVERY: Duration = Duration::from_secs(10 * 60);

/// Seconds between two visits of animals, picked at random; twice as long on battery.
const ANIMALS_EVERY: (f64, f64) = (2.0 * 60.0, 6.0 * 60.0);
/// Milliseconds between two steps while they pass.
const STEP: u32 = 33;
/// A visit that starts by this second of the minute is over before the clock has to change.
const LAST_START: u16 = 43;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

#[derive(Default)]
struct Frame {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

struct Passing {
    visit: Visit,
    since: Instant,
}

struct App {
    main: HWND,
    wall: Cell<HWND>,
    /// Drawn in an ordinary window, to look at it without touching the desktop (--window).
    preview: bool,
    renderer: Renderer,
    frame: RefCell<Frame>,
    updates: Updates,
    fixed_view: Cell<Option<View>>,
    drawn: Cell<Option<(u16, u16, u16)>>, // day, hour, minute
    stale: Cell<bool>,
    display_on: Cell<bool>,
    next_fetch: Cell<Instant>,
    animals: Cell<bool>,
    /// One visit after the other, to look at them (--animals).
    nonstop: bool,
    passing: RefCell<Option<Passing>>,
    next_visit: Cell<Instant>,
    /// Asked for in the menu or by a finished task, so it doesn't wait its turn.
    wanted: Cell<Option<Option<Kind>>>,
    dice: RefCell<Dice>,
    last_life: RefCell<Option<Life>>,
    taskbar_created: u32,
}

thread_local! {
    static APP: Cell<Option<&'static App>> = const { Cell::new(None) };
}

fn app() -> Option<&'static App> {
    APP.with(Cell::get)
}

fn local_time() -> SYSTEMTIME {
    let mut time = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut time) };
    time
}

fn describe(time: &SYSTEMTIME) -> Now {
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let weekday = (time.wDayOfWeek as usize + 6) % 7;
    let month = MONTHS[(time.wMonth.clamp(1, 12) - 1) as usize];
    Now { hour: time.wHour as u32, minute: time.wMinute as u32, date: format!("{} {} {month}", DAYS[weekday], time.wDay), weekday }
}

impl App {
    /// True while nobody can see the desktop, or while a game or full screen app needs the PC.
    fn resting(&self) -> bool {
        if !self.display_on.get() {
            return true;
        }
        if self.preview {
            return false;
        }
        let mut state = 0;
        let full_screen = unsafe { SHQueryUserNotificationState(&mut state) } == S_OK
            && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE);
        full_screen || desktop::is_covered()
    }

    /// Everything the wallpaper does happens here. Cheap when there is nothing to do.
    fn tick(&self) {
        if self.resting() {
            self.end_visit();
            self.wait(60_000);
            return;
        }
        if self.passing.borrow().is_some() {
            return; // drawing waits the few seconds until they are gone; the last step comes back here
        }
        if unsafe { IsWindow(self.wall.get()) } == 0 {
            // First run, or Explorer restarted and took the window with it.
            match desktop::attach() {
                Some(wall) => {
                    self.wall.set(wall);
                    self.stale.set(true);
                }
                None => {
                    self.set_tip("Horizon: waiting for the desktop");
                    self.wait(5_000);
                    return;
                }
            }
        }
        if Instant::now() >= self.next_fetch.get() {
            self.updates.ask();
            self.next_fetch.set(Instant::now() + fetch_every());
        }
        let time = local_time();
        let minute = (time.wDay, time.wHour, time.wMinute);
        if self.stale.get() || self.drawn.get() != Some(minute) {
            self.draw(&time);
            self.drawn.set(Some(minute));
            self.stale.set(false);
        }
        let until_minute = (60 - time.wSecond.min(59) as u32) * 1000 - time.wMilliseconds.min(999) as u32 + 50;
        // A retry can be due before the minute is over.
        let until_fetch = self.next_fetch.get().saturating_duration_since(Instant::now()).as_millis() as u32;
        let mut next = until_minute.min(until_fetch.saturating_add(50));
        if self.wanted.get().is_some() {
            self.start_visit(&time);
        } else if self.animals.get() && power() != Power::Saver {
            let due = self.next_visit.get().saturating_duration_since(Instant::now()).as_millis() as u32;
            if due > 0 {
                next = next.min(due + 1);
            } else if time.wSecond <= LAST_START {
                self.start_visit(&time);
            }
        }
        self.wait(next);
    }

    fn start_visit(&self, time: &SYSTEMTIME) {
        self.plan_visit();
        let asked = self.wanted.take().flatten();
        let now = describe(time);
        let view = self.fixed_view.get().unwrap_or_else(|| now.view());
        let shown = self.updates.shown();
        let (market, life) = (shown.market.as_ref(), shown.life.as_ref());
        let frame = self.frame.borrow();
        let size = (frame.width as u32, frame.height as u32);
        let mut dice = self.dice.borrow_mut();
        let kind = asked.unwrap_or_else(|| wildlife::pick(&mut dice, view, now.hour, time.wMonth == 12, market));
        let input = scene::Input { now: &now, view, market, life, note: &shown.note, size };
        if let Some(visit) = Visit::new(kind, wildlife::count(kind, market, life), &mut dice, &input, &self.renderer, &frame.pixels) {
            *self.passing.borrow_mut() = Some(Passing { visit, since: Instant::now() });
            unsafe { SetTimer(self.main, STEP_TIMER, STEP, None) };
        }
    }

    fn plan_visit(&self) {
        let seconds = match power() {
            _ if self.nonstop => 1.0,
            Power::Mains => self.dice.borrow_mut().between(ANIMALS_EVERY.0, ANIMALS_EVERY.1),
            _ => self.dice.borrow_mut().between(ANIMALS_EVERY.0, ANIMALS_EVERY.1) * 2.0,
        };
        self.next_visit.set(Instant::now() + Duration::from_secs_f64(seconds));
    }

    /// The animals move on a little.
    fn step(&self) {
        let mut over = true;
        if let Some(Passing { visit, since }) = self.passing.borrow_mut().as_mut() {
            let time = since.elapsed().as_secs_f64();
            self.repaint(&visit.step(time, &mut self.frame.borrow_mut().pixels));
            over = time >= visit.seconds();
        }
        if over {
            self.end_visit();
            self.tick();
        }
    }

    /// Takes the animals away at once, if there are any.
    fn end_visit(&self) {
        if let Some(mut passing) = self.passing.take() {
            unsafe { KillTimer(self.main, STEP_TIMER) };
            self.repaint(&passing.visit.clear(&mut self.frame.borrow_mut().pixels));
            self.plan_visit();
        }
    }

    fn repaint(&self, areas: &[Area]) {
        for area in areas {
            let area = RECT { left: area.left as i32, top: area.top as i32, right: area.right as i32, bottom: area.bottom as i32 };
            unsafe { InvalidateRect(self.wall.get(), &area, 0) };
        }
    }

    /// A deer runs by when you finish a task, a herd when it was the last one of the day.
    fn notice_finished_task(&self) {
        let shown = self.updates.shown();
        let life = shown.life.filter(|_| shown.real);
        if let (Some(before), Some(now)) = (self.last_life.borrow().as_ref(), life.as_ref()) {
            if self.animals.get() && power() != Power::Saver && wildlife::finished_a_task(before, now) {
                self.wanted.set(Some(Some(if now.tasks_done >= now.tasks_total { Kind::Herd } else { Kind::Deer })));
            }
        }
        *self.last_life.borrow_mut() = life;
    }

    /// Draws again now, also when animals are passing.
    fn redraw(&self) {
        self.end_visit();
        self.stale.set(true);
        self.tick();
    }

    fn wait(&self, milliseconds: u32) {
        // Lets Windows fire this together with other timers, so it never wakes the processor by itself.
        unsafe { SetCoalescableTimer(self.main, TIMER, milliseconds, None, 1000) };
    }

    fn draw(&self, time: &SYSTEMTIME) {
        let wall = self.wall.get();
        if !self.preview {
            desktop::place(wall);
        }
        let mut area = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        unsafe { GetClientRect(wall, &mut area) };
        if area.right <= 0 || area.bottom <= 0 {
            return;
        }
        let now = describe(time);
        let view = self.fixed_view.get().unwrap_or_else(|| now.view());
        let size = (area.right as u32, area.bottom as u32);
        let shown = self.updates.shown();
        let svg = scene::draw(&scene::Input { now: &now, view, market: shown.market.as_ref(), life: shown.life.as_ref(), note: &shown.note, size });
        if let Some(pixels) = self.renderer.bgrx(&svg, size.0, size.1) {
            *self.frame.borrow_mut() = Frame { width: area.right, height: area.bottom, pixels };
            unsafe { InvalidateRect(wall, null(), 0) };
        }
        self.set_tip(&shown.tip);
    }

    fn refresh(&self) {
        self.next_fetch.set(Instant::now());
        self.redraw();
    }

    fn tray(&self) -> NOTIFYICONDATAW {
        let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = self.main;
        data.uID = 1;
        data
    }

    fn add_tray(&self) {
        let mut data = self.tray();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = icon();
        copy_text(&mut data.szTip, "Horizon");
        unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
    }

    fn set_tip(&self, tip: &str) {
        let mut data = self.tray();
        data.uFlags = NIF_TIP;
        copy_text(&mut data.szTip, tip);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
    }

    fn menu(&self) {
        unsafe {
            let menu = CreatePopupMenu();
            let add = |id: usize, text: &str, checked: bool| {
                AppendMenuW(menu, if checked { MF_STRING | MF_CHECKED } else { MF_STRING }, id, wide(text).as_ptr());
            };
            let line = || AppendMenuW(menu, MF_SEPARATOR, 0, null());
            let view = self.fixed_view.get();
            add(MENU_AUTO, "Follow the time of day", view.is_none());
            add(MENU_DAY, "Always market hours", view == Some(View::Day));
            add(MENU_EVENING, "Always evening", view == Some(View::Evening));
            line();
            add(MENU_ANIMALS, "Animals", self.animals.get());
            if self.animals.get() {
                add(MENU_SHOW_ANIMALS, "Show some animals now", false);
            }
            line();
            add(MENU_REFRESH, "Refresh now", false);
            add(MENU_CONNECT, "Connect your apps...", false);
            add(MENU_STARTUP, "Start with Windows", settings::starts_with_windows());
            line();
            add(MENU_QUIT, "Quit Horizon", false);
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            SetForegroundWindow(self.main); // or the menu stays open when you click elsewhere
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, self.main, null());
            DestroyMenu(menu);
            self.choose(chosen as usize);
        }
    }

    fn choose(&self, item: usize) {
        match item {
            MENU_AUTO | MENU_DAY | MENU_EVENING => {
                self.fixed_view.set(match item {
                    MENU_DAY => Some(View::Day),
                    MENU_EVENING => Some(View::Evening),
                    _ => None,
                });
                settings::set_view(self.fixed_view.get());
                self.redraw();
            }
            MENU_ANIMALS => {
                self.animals.set(!self.animals.get());
                settings::set_animals(self.animals.get());
                self.wanted.set(None);
                self.end_visit();
                self.tick();
            }
            MENU_SHOW_ANIMALS => {
                self.end_visit();
                self.wanted.set(Some(None));
                self.tick();
            }
            MENU_REFRESH => self.refresh(),
            MENU_CONNECT => {
                if connect::ask(self.main) {
                    self.updates.forget();
                    self.refresh();
                }
            }
            MENU_STARTUP => settings::set_starts_with_windows(!settings::starts_with_windows()),
            MENU_QUIT => unsafe {
                DestroyWindow(self.main);
            },
            _ => {}
        }
    }
}

fn copy_text(into: &mut [u16], text: &str) {
    let room = into.len() - 1;
    for (slot, unit) in into.iter_mut().zip(text.encode_utf16().take(room).chain(Some(0))) {
        *slot = unit;
    }
}

pub fn icon() -> HICON {
    unsafe { LoadIconW(GetModuleHandleW(null()), ICON as *const u16) }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Power {
    Mains,
    Battery,
    /// Windows' battery saver is on.
    Saver,
}

fn power() -> Power {
    let mut power: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    match unsafe { GetSystemPowerStatus(&mut power) } {
        0 => Power::Mains,
        _ if power.SystemStatusFlag == 1 => Power::Saver,
        _ if power.ACLineStatus == 0 => Power::Battery,
        _ => Power::Mains,
    }
}

/// More often while the Colombo exchange is open, less often on battery.
fn fetch_every() -> Duration {
    let time = local_time();
    let minutes = time.wHour as u32 * 60 + time.wMinute as u32;
    let open = (1..=5).contains(&time.wDayOfWeek) && (9 * 60 + 30..14 * 60 + 40).contains(&minutes);
    let every = if open { MARKET_OPEN_EVERY } else { OTHERWISE_EVERY };
    match power() {
        Power::Mains => every,
        Power::Battery => every * 2,
        Power::Saver => every * 4,
    }
}

pub unsafe extern "system" fn wall_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => {
            let mut paint = std::mem::zeroed();
            let dc = BeginPaint(window, &mut paint);
            if let Some(Ok(frame)) = app().map(|app| app.frame.try_borrow()) {
                // Only the part that changed: a few small areas while animals pass, otherwise everything.
                let part = paint.rcPaint;
                let (left, top) = (part.left.clamp(0, frame.width), part.top.clamp(0, frame.height));
                let (w, h) = (part.right.min(frame.width) - left, part.bottom.min(frame.height) - top);
                if w > 0 && h > 0 {
                    let mut info: BITMAPINFO = std::mem::zeroed();
                    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                    info.bmiHeader.biWidth = frame.width;
                    info.bmiHeader.biHeight = -h; // first row at the top
                    info.bmiHeader.biPlanes = 1;
                    info.bmiHeader.biBitCount = 32;
                    info.bmiHeader.biCompression = BI_RGB;
                    let rows = &frame.pixels[(top * frame.width * 4) as usize..];
                    SetDIBitsToDevice(dc, left, top, w as u32, h as u32, left, 0, 0, h as u32, rows.as_ptr().cast(), &info, DIB_RGB_COLORS);
                }
            }
            EndPaint(window, &paint);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            if let Some(app) = app().filter(|app| app.preview && app.wall.get() == window) {
                app.redraw();
            }
            0
        }
        WM_CLOSE => {
            if let Some(app) = app() {
                DestroyWindow(app.main);
            }
            0
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

unsafe extern "system" fn main_proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(app) = app() else { return DefWindowProcW(window, message, wparam, lparam) };
    match message {
        WM_TIMER if wparam == STEP_TIMER => app.step(),
        WM_TIMER => app.tick(),
        NEW_NUMBERS => {
            let unreached = app.updates.unreached();
            if unreached > 0 {
                app.next_fetch.set(Instant::now() + horizon::feed::retry_after(unreached, fetch_every()));
            }
            app.notice_finished_task();
            app.stale.set(true);
            app.tick();
        }
        TRAY if matches!(lparam as u32, WM_RBUTTONUP | WM_LBUTTONUP) => app.menu(),
        WM_DISPLAYCHANGE | WM_TIMECHANGE => app.redraw(),
        WM_POWERBROADCAST => {
            if wparam as u32 == PBT_POWERSETTINGCHANGE && lparam != 0 {
                let setting = &*(lparam as *const POWERBROADCAST_SETTING);
                if setting.PowerSetting.data1 == DISPLAY_STATE.data1 {
                    app.display_on.set(setting.Data[0] != 0);
                    app.tick();
                }
            }
            return 1;
        }
        WM_DESTROY => {
            Shell_NotifyIconW(NIM_DELETE, &app.tray());
            let wall = app.wall.get();
            if IsWindow(wall) != 0 {
                desktop::detach(wall);
            }
            PostQuitMessage(0);
        }
        message if message == app.taskbar_created => {
            app.add_tray(); // Explorer restarted
            app.tick();
        }
        _ => return DefWindowProcW(window, message, wparam, lparam),
    }
    0
}

/// Another window came to the front: the desktop may just have been covered or uncovered.
unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    if let Some(app) = app() {
        app.wait(400); // after the window has finished moving
    }
}

fn register(class: &str, procedure: WNDPROC) {
    let name = wide(class);
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: procedure,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: unsafe { GetModuleHandleW(null()) },
        hIcon: icon(),
        hCursor: unsafe { LoadCursorW(null_mut(), IDC_ARROW) },
        hbrBackground: (COLOR_BTNFACE + 1) as usize as HBRUSH,
        lpszMenuName: null(),
        lpszClassName: name.as_ptr(),
    };
    unsafe { RegisterClassW(&class) };
}

/// For letters the bundled font doesn't have: Sinhala and other scripts, and symbols.
fn extra_fonts() -> Vec<std::path::PathBuf> {
    let windows = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), std::path::PathBuf::from);
    ["segoeui.ttf", "Nirmala.ttc", "Nirmala.ttf", "seguisym.ttf"].iter().map(|name| windows.join("Fonts").join(name)).filter(|path| path.exists()).collect()
}

pub fn run() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let preview = arguments.iter().any(|a| a == "--window");
    let fixed_view = arguments.iter().find_map(|a| match a.as_str() {
        "--day" => Some(View::Day),
        "--evening" => Some(View::Evening),
        _ => None,
    });
    let nonstop = arguments.iter().any(|a| a == "--animals");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // One Horizon at a time. The handle stays open until the app ends.
        let _only = CreateMutexW(null(), 0, wide("Local\\HorizonWallpaper").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS && !preview {
            return;
        }
        register("HorizonMain", Some(main_proc));
        register("HorizonWall", Some(wall_proc));
        register("HorizonConnect", Some(connect::procedure));

        let instance = GetModuleHandleW(null());
        // An ordinary hidden window: message-only ones don't hear that Explorer restarted.
        let main = CreateWindowExW(0, wide("HorizonMain").as_ptr(), wide("Horizon").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        if main.is_null() {
            return;
        }
        let wall = if preview {
            let style = WS_OVERLAPPEDWINDOW | WS_VISIBLE;
            CreateWindowExW(0, wide("HorizonWall").as_ptr(), wide("Horizon preview").as_ptr(), style, 40, 40, 1296, 759, null_mut(), null_mut(), instance, null())
        } else {
            null_mut()
        };
        let app: &'static App = Box::leak(Box::new(App {
            main,
            wall: Cell::new(wall),
            preview,
            renderer: Renderer::new(&extra_fonts()),
            frame: RefCell::default(),
            updates: Updates::start(main),
            fixed_view: Cell::new(fixed_view.or_else(|| if preview { None } else { settings::view() })),
            drawn: Cell::new(None),
            stale: Cell::new(true),
            display_on: Cell::new(true),
            next_fetch: Cell::new(Instant::now()),
            animals: Cell::new(nonstop || settings::animals()),
            nonstop,
            passing: RefCell::default(),
            next_visit: Cell::new(Instant::now() + Duration::from_secs(if nonstop { 1 } else { 30 })),
            wanted: Cell::default(),
            dice: RefCell::new(Dice(SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |since| since.as_nanos() as u64))),
            last_life: RefCell::default(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        }));
        APP.with(|slot| slot.set(Some(app)));
        app.add_tray();
        RegisterPowerSettingNotification(main, &DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        app.tick();
        if arguments.iter().any(|a| a == "--connect") {
            app.choose(MENU_CONNECT);
        }

        let mut message = std::mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
