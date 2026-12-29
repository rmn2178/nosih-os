#![windows_subsystem = "windows"]
use std::{
    env, fs,
    mem::size_of,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    time::Instant,
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{Com::*, LibraryLoader::*, Threading::*},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn config() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap())
        .join("NosihOS")
        .join("pins.txt")
}
fn defaults() -> Vec<String> {
    let win = env::var("SystemRoot").unwrap();
    let mut paths = vec![
        format!(r"{win}\explorer.exe"),
        format!(
            r"{}\Microsoft\Edge\Application\msedge.exe",
            env::var("ProgramFiles(x86)").unwrap_or_default()
        ),
    ];
    for exe in ["notepad", "calc", "cmd", "mspaint", "Taskmgr"] {
        paths.push(format!(r"{win}\System32\{exe}.exe"))
    }
    paths
}
struct Pin {
    path: String,
    icon: HICON,
    window: HWND,
    zoom: f32,
}
impl Drop for Pin {
    fn drop(&mut self) {
        unsafe {
            DestroyIcon(self.icon);
        }
    }
}
fn add(pins: &mut Vec<Pin>, path: String) {
    if pins.len() >= 16
        || !path.to_ascii_lowercase().ends_with(".exe")
        || !Path::new(&path).is_file()
        || pins.iter().any(|p| p.path.eq_ignore_ascii_case(&path))
    {
        return;
    }
    unsafe {
        let mut icon = null_mut();
        ExtractIconExW(wide(&path).as_ptr(), 0, &mut icon, null_mut(), 1);
        if icon.is_null() {
            icon = CopyIcon(LoadIconW(null_mut(), IDI_APPLICATION))
        }
        pins.push(Pin {
            path,
            icon,
            window: null_mut(),
            zoom: 0.,
        });
    }
}
fn save(pins: &[Pin]) {
    let path = config();
    if fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| {
            fs::write(
                path,
                pins.iter()
                    .map(|p| p.path.as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        })
        .is_err()
    {
        unsafe {
            MessageBoxW(
                null_mut(),
                w!("Unable to save pins."),
                w!("Nosih OS"),
                MB_ICONERROR,
            );
        }
    }
}
unsafe extern "system" fn inspect(h: HWND, data: LPARAM) -> i32 {
    if IsWindowVisible(h) == 0
        || GetWindow(h, GW_OWNER) != null_mut()
        || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
    {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return 1;
    }
    let mut buf = [0; 1024];
    let mut len = 1024;
    let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(proc);
    if ok != 0 {
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        for p in &mut *(data as *mut Vec<Pin>) {
            if p.window.is_null() && p.path.eq_ignore_ascii_case(&path) {
                p.window = h
            }
        }
    }
    1
}
unsafe fn refresh(pins: &mut Vec<Pin>) {
    for p in pins.iter_mut() {
        p.window = null_mut()
    }
    EnumWindows(Some(inspect), pins as *mut _ as isize);
}

// A top-down premultiplied BGRA surface. Keep the static glass layer between frames.
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    base: Vec<u32>,
    width: i32,
    height: i32,
    step: i32,
    pos: POINT,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
fn color(rgb: [f32; 3], a: f32) -> u32 {
    let a = a.clamp(0., 1.);
    rgb.into_iter()
        .fold((255. * a) as u32, |v, c| (v << 8) | (c * a) as u32)
}
fn glass(x: f32, y: f32, width: f32) -> u32 {
    let dx = (x - width / 2.).abs() - width / 2. + 30.;
    let dy = (y - 66.).abs() - 10.;
    let d = dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - 22.;
    if d > 0. {
        return color([5., 9., 20.], 0.24 * (1. - d / 8.).max(0.).powi(2));
    }
    let t = ((98. - y) / 64.).clamp(0., 1.);
    if d > -1.3 {
        return color([222., 239., 255.], 0.36 + t * 0.42);
    }
    let light = 45. * t * t + 18. * (1. + d / 5.).max(0.);
    color([24. + light, 32. + light, 51. + light], 0.78)
}
fn hit(x: i32, step: i32, n: usize) -> Option<usize> {
    let i = (x - step / 4).div_euclid(step);
    (i >= 0 && (i as usize) < n).then_some(i as usize)
}
impl Surface {
    unsafe fn create(n: usize) -> Self {
        let mut r = std::mem::zeroed::<RECT>();
        assert_ne!(
            SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0),
            0
        );
        let step = (56 * GetDpiForSystem() as i32 / 96)
            .min((r.right - r.left - 12) * 2 / (2 * n as i32 + 1))
            .max(12);
        let width = n as i32 * step + step / 2;
        let height = 106 * step / 56;
        let pos = POINT {
            x: (r.left + r.right - width) / 2,
            y: r.bottom - height - 3,
        };
        let dc = CreateCompatibleDC(null_mut());
        let mut info = std::mem::zeroed::<BITMAPINFO>();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as _,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..std::mem::zeroed()
        };
        let mut bits = null_mut();
        let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        assert!(!bmp.is_null());
        let old = SelectObject(dc, bmp);
        let k = 56. / step as f32;
        let base = (0..width * height)
            .map(|i| {
                glass(
                    (i % width) as f32 * k,
                    (i / width) as f32 * k,
                    width as f32 * k,
                )
            })
            .collect();
        Self {
            dc,
            bmp,
            old,
            bits: bits.cast(),
            base,
            width,
            height,
            step,
            pos,
        }
    }
    unsafe fn paint(&self, h: HWND, pins: &[Pin], bounce: Option<(usize, Instant)>) -> bool {
        GdiFlush();
        self.bits
            .copy_from_nonoverlapping(self.base.as_ptr(), self.base.len());
        let k = self.step as f32 / 56.;
        for (i, p) in pins.iter().enumerate() {
            let cx = self.step / 4 + self.step * i as i32 + self.step / 2;
            let size = ((40. + 16. * p.zoom) * k).round() as i32;
            let lift = bounce.filter(|b| b.0 == i).map_or(0., |b| {
                12. * (b.1.elapsed().as_secs_f32().min(0.32) * std::f32::consts::PI / 0.32).sin()
            });
            let y = ((63. - 10. * p.zoom - lift) * k) as i32 - size / 2;
            DrawIconEx(
                self.dc,
                cx - size / 2,
                y,
                p.icon,
                size,
                size,
                0,
                null_mut(),
                DI_NORMAL,
            );
            if !p.window.is_null() {
                let radius = (2.2 * k).round().max(1.) as i32;
                for dy in -radius..=radius {
                    for dx in -radius..=radius {
                        if dx * dx + dy * dy <= radius * radius {
                            let idx = ((90. * k) as i32 + dy) * self.width + cx + dx;
                            if (0..self.width * self.height).contains(&idx) {
                                *self.bits.add(idx as usize) = 0xffe7f6ff
                            }
                        }
                    }
                }
            }
        }
        UpdateLayeredWindow(
            h,
            null_mut(),
            &self.pos,
            &SIZE {
                cx: self.width,
                cy: self.height,
            },
            self.dc,
            &std::mem::zeroed::<POINT>(),
            0,
            &BLENDFUNCTION {
                BlendOp: 0,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: 1,
            },
            ULW_ALPHA,
        ) != 0
    }
}
use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::UI::Controls::Dialogs::*;
static SHELL: AtomicU32 = AtomicU32::new(0);
const LAYOUT: u32 = WM_APP + 1;
const LEAVE: u32 = 0x2a3;
unsafe extern "system" fn proc(h: HWND, m: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    if m != 0 && m == SHELL.load(Ordering::Relaxed) {
        if matches!(a, 1 | 2 | 4 | 0x8004) {
            SetTimer(h, 2, 180, None);
        }
        return 0;
    }
    match m {
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
            PostMessageW(h, LAYOUT, 0, 0);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, m, a, b),
    }
}
unsafe fn choose(h: HWND) -> Option<String> {
    let mut file = [0; 4096];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFilter: w!("Applications\0*.exe\0"),
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as _,
        Flags: OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR,
        ..std::mem::zeroed()
    };
    if GetOpenFileNameW(&mut dialog) == 0 {
        return None;
    }
    Some(String::from_utf16_lossy(
        &file[..file.iter().position(|&x| x == 0)?],
    ))
}
unsafe fn menu(h: HWND, pins: &mut Vec<Pin>, over: Option<usize>) -> bool {
    let menu = CreatePopupMenu();
    if let Some(i) = over {
        let label = Path::new(&pins[i].path)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        AppendMenuW(menu, MF_GRAYED, 0, wide(&label).as_ptr());
        if pins.len() > 1 {
            AppendMenuW(menu, 0, 1, w!("Unpin"));
        }
    }
    if pins.len() < 16 {
        AppendMenuW(menu, 0, 2, w!("Pin application…"));
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, 0, 3, w!("Quit Nosih OS"));
    let mut pt = std::mem::zeroed::<POINT>();
    GetCursorPos(&mut pt);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        h,
        null(),
    );
    DestroyMenu(menu);
    match id {
        1 => {
            pins.remove(over.unwrap());
            save(pins);
        }
        2 => {
            if let Some(path) = choose(h) {
                add(pins, path);
                save(pins);
            }
        }
        3 => return false,
        _ => {}
    }
    true
}
unsafe fn launch(h: HWND, p: &Pin) {
    if !p.window.is_null() && IsWindow(p.window) != 0 {
        if IsIconic(p.window) != 0 {
            ShowWindowAsync(p.window, SW_RESTORE);
        }
        SetForegroundWindow(p.window);
    } else if ShellExecuteW(
        h,
        null(),
        wide(&p.path).as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
    ) as usize
        <= 32
    {
        MessageBoxW(
            h,
            w!("Windows could not open this application."),
            w!("Nosih OS"),
            MB_ICONERROR,
        );
    }
}
fn animate(pins: &mut [Pin], over: Option<usize>) -> bool {
    let mut moving = false;
    for (i, p) in pins.iter_mut().enumerate() {
        let target = match over.map(|j| j.abs_diff(i)) {
            Some(0) => 1.,
            Some(1) => 0.25,
            _ => 0.,
        };
        let delta: f32 = target - p.zoom;
        if delta.abs() < 0.02 {
            p.zoom = target
        } else {
            p.zoom += delta * 0.38;
            moving = true
        }
    }
    moving
}
fn main() {
    unsafe {
        let test = env::args().any(|a| a == "--smoke-test");
        let class = w!("NosihOS.RustDock");
        if !test && !FindWindowW(class, null()).is_null() {
            return;
        }
        SetProcessDPIAware();
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let instance = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: class,
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class,
            w!("Nosih OS"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        assert!(!h.is_null());
        let mut pins = Vec::new();
        if let Ok(s) = fs::read_to_string(config()) {
            for path in s.lines() {
                add(&mut pins, path.to_owned())
            }
        }
        if pins.is_empty() {
            for path in defaults() {
                add(&mut pins, path)
            }
        }
        assert!(!pins.is_empty());
        let mut surface = Surface::create(pins.len());
        refresh(&mut pins);
        assert!(surface.paint(h, &pins, None));
        if test {
            for _ in 0..16 {
                animate(&mut pins, Some(0));
                assert!(surface.paint(h, &pins, None));
            }
            assert!(!animate(&mut pins, Some(0)));
            DestroyWindow(h);
            CoUninitialize();
            return;
        }
        SHELL.store(RegisterWindowMessageW(w!("SHELLHOOK")), Ordering::Relaxed);
        RegisterShellHookWindow(h);
        if env::args().any(|a| a == "--idle-test") {
            SetTimer(h, 3, 7000, None);
        } else {
            ShowWindow(h, SW_SHOWNOACTIVATE);
        }
        let mut msg = std::mem::zeroed::<MSG>();
        let mut over = None;
        let mut down = None;
        let mut dragged = false;
        let mut bounce = None;
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd == h {
                let x = msg.lParam as i16 as i32;
                let at = hit(x, surface.step, pins.len());
                match msg.message {
                    WM_TIMER if msg.wParam == 3 => break,
                    WM_MOUSEMOVE => {
                        if down.is_some() && GetCapture() != h {
                            down = None;
                            dragged = false;
                        }
                        if over != at {
                            over = at;
                            let mut track = TRACKMOUSEEVENT {
                                cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                                dwFlags: TME_LEAVE,
                                hwndTrack: h,
                                dwHoverTime: 0,
                            };
                            TrackMouseEvent(&mut track);
                            if let (Some(i), Some(j)) = (down, at) {
                                if i != j {
                                    let p = pins.remove(i);
                                    pins.insert(j, p);
                                    down = Some(j);
                                    dragged = true;
                                    bounce = None;
                                }
                            }
                            SetTimer(h, 1, 16, None);
                        }
                    }
                    LEAVE => {
                        over = None;
                        SetTimer(h, 1, 16, None);
                    }
                    WM_LBUTTONDOWN => {
                        down = at;
                        dragged = false;
                        SetCapture(h);
                    }
                    WM_LBUTTONUP => {
                        ReleaseCapture();
                        if dragged {
                            save(&pins)
                        } else if let Some(i) = down.filter(|i| Some(*i) == at) {
                            refresh(&mut pins);
                            launch(h, &pins[i]);
                            bounce = Some((i, Instant::now()));
                            SetTimer(h, 1, 16, None);
                            SetTimer(h, 2, 450, None);
                        }
                        down = None;
                    }
                    WM_RBUTTONUP => {
                        down = None;
                        over = None;
                        bounce = None;
                        if !menu(h, &mut pins, at) {
                            break;
                        }
                        PostMessageW(h, LAYOUT, 0, 0);
                        SetTimer(h, 1, 16, None);
                    }
                    LAYOUT => {
                        surface = Surface::create(pins.len());
                        refresh(&mut pins);
                        surface.paint(h, &pins, bounce);
                    }
                    WM_TIMER if msg.wParam == 2 => {
                        KillTimer(h, 2);
                        refresh(&mut pins);
                        surface.paint(h, &pins, bounce);
                    }
                    WM_TIMER if msg.wParam == 1 => {
                        if bounce.is_some_and(|(_, t)| t.elapsed().as_millis() >= 320) {
                            bounce = None
                        }
                        if !animate(&mut pins, over) && bounce.is_none() {
                            KillTimer(h, 1);
                        }
                        surface.paint(h, &pins, bounce);
                    }
                    _ => {}
                }
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DeregisterShellHookWindow(h);
        DestroyWindow(h);
        CoUninitialize();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hit_bounds() {
        assert_eq!(hit(-1, 56, 2), None);
        assert_eq!(hit(14, 56, 2), Some(0));
        assert_eq!(hit(70, 56, 2), Some(1));
        assert_eq!(hit(126, 56, 2), None);
    }
    #[test]
    fn transparent_corners() {
        assert_eq!(glass(0., 0., 360.), 0);
        assert!(glass(90., 60., 360.) >> 24 > 150);
    }
}
