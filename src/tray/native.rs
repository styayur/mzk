//! Win32 plumbing. Window messages carry numeric actions only. No Rust pointers
//! cross the callback boundary, including during modal menus and folder dialogs.
use super::*;
use anyhow::{Context, ensure};
use std::{
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
    sync::OnceLock,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Globalization::GetUserDefaultUILanguage,
        Graphics::Gdi::*,
        System::{
            Com::*, LibraryLoader::GetModuleHandleW, SystemServices::*, Threading::CreateMutexW,
        },
        UI::{
            Controls::{EM_SETCUEBANNER, EM_SETLIMITTEXT},
            HiDpi::GetDpiForSystem,
            Input::KeyboardAndMouse::{EnableWindow, SetFocus, VK_ESCAPE, VK_RETURN},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const ACTION: u32 = WM_APP + 2;
const CLASS: *const u16 = w!("mzk.TrayWindow");
static TASKBAR: OnceLock<u32> = OnceLock::new();

pub fn tr(en: &'static str, zh: &'static str) -> &'static str {
    if unsafe { GetUserDefaultUILanguage() } & 0x3ff == 4 {
        zh
    } else {
        en
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn alert(text: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            w!("mzk"),
            MB_OK | MB_ICONERROR,
        );
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Forward notifications to the outer loop so callbacks remain reentrant.
    unsafe {
        match msg {
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
            }
            WM_DESTROY => PostQuitMessage(0),
            WM_COMMAND => {
                let id = wp & 0xffff;
                let code = (wp >> 16) as u32;
                let action = match (id, code) {
                    (LIST, LBN_DBLCLK) => PLAY,
                    (LIST, LBN_SELCHANGE) => DETAILS,
                    (SOURCE, CBN_SELCHANGE) => SOURCE,
                    (_, BN_CLICKED) => id,
                    _ => return 0,
                };
                PostMessageW(hwnd, ACTION, action, 0);
            }
            TRAY => match lp as u32 {
                WM_LBUTTONUP => {
                    PostMessageW(hwnd, ACTION, OPEN, 0);
                }
                WM_RBUTTONUP => {
                    PostMessageW(hwnd, ACTION, MENU, 0);
                }
                _ => {}
            },
            _ if msg != 0 && TASKBAR.get() == Some(&msg) => {
                PostMessageW(hwnd, ACTION, RESTORE_ICON, 0);
            }
            _ => return DefWindowProcW(hwnd, msg, wp, lp),
        }
    }
    0
}

// A 32 px equalizer mark. CreateIcon takes a monochrome AND mask and BGRA pixels.
fn icon(instance: HINSTANCE) -> HICON {
    let mut pixels = [0u32; 32 * 32];
    let mut mask = [0xff; 32 * 4];
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (i % 32, i / 32);
        let (dx, dy) = (x.abs_diff(x.clamp(8, 23)), y.abs_diff(y.clamp(8, 23)));
        if dx * dx + dy * dy <= 64 {
            mask[i / 8] &= !(0x80 >> (x % 8));
            let height = match x {
                5..=8 => 5,
                11..=14 => 11,
                17..=20 => 8,
                23..=26 => 4,
                _ => 0,
            };
            *pixel = if (16 - height..16 + height).contains(&y) {
                0xff65efd2
            } else {
                0xff142b38
            };
        }
    }
    unsafe {
        CreateIcon(
            instance,
            32,
            32,
            1,
            32,
            mask.as_ptr(),
            pixels.as_ptr().cast(),
        )
    }
}

pub struct Window {
    hwnd: HWND,
    notify: NOTIFYICONDATAW,
    font: HFONT,
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.notify);
            DestroyWindow(self.hwnd);
            DeleteObject(self.font);
            DestroyIcon(self.notify.hIcon);
        }
    }
}

pub fn run() -> Result<()> {
    unsafe {
        SetProcessDPIAware();
        let mutex = CreateMutexW(null(), 0, w!("Local\\mzk.TrayWindow"));
        ensure!(!mutex.is_null(), "could not create tray instance lock");
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(mutex);
            let other = FindWindowW(CLASS, null());
            ensure!(!other.is_null(), "mzk tray is starting; try again shortly");
            PostMessageW(other, ACTION, OPEN, 0);
            return Ok(());
        }
        let result = if CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32) >= 0 {
            let result = Window::new().and_then(super::event_loop);
            CoUninitialize();
            result
        } else {
            Err(anyhow::anyhow!("cannot initialize the folder picker"))
        };
        CloseHandle(mutex);
        result
    }
}

impl Window {
    fn new() -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                lpszClassName: CLASS,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: (COLOR_BTNFACE + 1) as HBRUSH,
                ..Default::default()
            };
            ensure!(
                RegisterClassW(&class) != 0,
                "cannot register mzk tray window"
            );
            TASKBAR.get_or_init(|| RegisterWindowMessageW(w!("TaskbarCreated")));
            let dpi = GetDpiForSystem() as i32;
            let scale = |n: i32| (n * dpi + 48) / 96;
            let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let mut rect = RECT {
                right: scale(576),
                bottom: scale(478),
                ..Default::default()
            };
            AdjustWindowRect(&mut rect, style, 0);
            let hwnd = CreateWindowExW(
                0,
                CLASS,
                w!("mzk"),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            ensure!(!hwnd.is_null(), "cannot create mzk tray window");
            let font = CreateFontW(
                -scale(15),
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                wide(tr("Segoe UI", "Microsoft YaHei UI")).as_ptr(),
            );
            let mut notify = NOTIFYICONDATAW {
                cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: 1,
                uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
                uCallbackMessage: TRAY,
                hIcon: icon(instance),
                ..Default::default()
            };
            notify.szTip[..3].copy_from_slice(&[109, 122, 107]);
            let window = Self { hwnd, notify, font };
            ensure!(!notify.hIcon.is_null(), "cannot create mzk icon");
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, notify.hIcon as isize);
            let child = |id: usize, class, text: &str, style, x, y, width, height| -> Result<()> {
                let control = CreateWindowExW(
                    0,
                    class,
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    scale(x),
                    scale(y),
                    scale(width),
                    scale(height),
                    hwnd,
                    id as HMENU,
                    instance,
                    null(),
                );
                ensure!(!control.is_null(), "cannot create mzk control {id}");
                SendMessageW(control, WM_SETFONT, font as usize, 0);
                Ok(())
            };
            let button = |id, text: &str, x, y, width| {
                child(id, w!("BUTTON"), text, WS_TABSTOP, x, y, width, 31)
            };
            child(
                NOW,
                w!("STATIC"),
                "mzk",
                SS_NOPREFIX | SS_ENDELLIPSIS,
                16,
                19,
                327,
                24,
            )?;
            button(ADD, tr("+ Folder", "+ 添加目录"), 351, 13, 102)?;
            button(FOLDERS, tr("Folders", "管理目录"), 461, 13, 99)?;
            child(
                SOURCE,
                w!("COMBOBOX"),
                "",
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
                16,
                58,
                161,
                200,
            )?;
            for text in [
                tr("Local music", "本地曲库"),
                tr("Jamendo search", "Jamendo 搜索"),
                tr("Jamendo weekly", "Jamendo 周热门"),
                tr("Jamendo tag", "Jamendo 标签"),
            ] {
                window.send(SOURCE, CB_ADDSTRING, 0, wide(text).as_ptr() as isize);
            }
            window.set_source(0);
            child(
                QUERY,
                w!("EDIT"),
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                186,
                58,
                281,
                27,
            )?;
            window.send(QUERY, EM_SETLIMITTEXT, 4096, 0);
            button(SEARCH, tr("Search", "搜索"), 475, 56, 85)?;
            child(
                LIST,
                w!("LISTBOX"),
                "",
                WS_TABSTOP | WS_BORDER | WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
                16,
                99,
                544,
                184,
            )?;
            child(
                INFO,
                w!("STATIC"),
                "",
                SS_NOPREFIX | SS_ENDELLIPSIS,
                16,
                298,
                352,
                24,
            )?;
            button(BACK, tr("Page −", "上一页"), 377, 290, 88)?;
            button(MORE, tr("Page +", "下一页"), 473, 290, 87)?;
            child(
                CREDIT,
                w!("EDIT"),
                "",
                WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
                16,
                333,
                544,
                82,
            )?;
            for (i, (id, text)) in [
                (PLAY, tr("Play", "播放")),
                (PREV, tr("Previous", "上一首")),
                (NEXT, tr("Next", "下一首")),
                (TOGGLE, tr("Pause", "暂停")),
                (STOP, tr("Stop", "停止")),
                (SHUFFLE, tr("Mix local", "本地随机")),
            ]
            .into_iter()
            .enumerate()
            {
                button(id, text, 16 + 92 * i as i32, 431, 84)?;
            }
            window.add_icon()?;
            ensure!(
                SetTimer(hwnd, 1, 2000, None) != 0,
                "cannot start tray status timer"
            );
            window.show();
            Ok(window)
        }
    }

    pub fn add_icon(&self) -> Result<()> {
        ensure!(
            unsafe { Shell_NotifyIconW(NIM_ADD, &self.notify) } != 0,
            "Windows notification area unavailable"
        );
        Ok(())
    }

    pub fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_RESTORE);
            SetForegroundWindow(self.hwnd);
            SetFocus(GetDlgItem(self.hwnd, QUERY as i32));
        }
    }

    pub fn visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd) != 0 }
    }

    pub fn next(&self) -> Result<usize> {
        unsafe {
            let mut msg = MSG::default();
            loop {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => anyhow::bail!("Windows message loop failed"),
                    0 => return Ok(EXIT),
                    _ => {}
                }
                if msg.hwnd == self.hwnd {
                    match msg.message {
                        ACTION => return Ok(msg.wParam),
                        WM_TIMER => return Ok(TICK),
                        _ => {}
                    }
                }
                if msg.message == WM_KEYDOWN {
                    match msg.wParam as u16 {
                        VK_ESCAPE => {
                            ShowWindow(self.hwnd, SW_HIDE);
                            continue;
                        }
                        VK_RETURN if msg.hwnd == GetDlgItem(self.hwnd, QUERY as i32) => {
                            return Ok(SEARCH);
                        }
                        VK_RETURN if msg.hwnd == GetDlgItem(self.hwnd, LIST as i32) => {
                            return Ok(PLAY);
                        }
                        _ => {}
                    }
                }
                if IsDialogMessageW(self.hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    pub fn wakeup(&self) -> impl Fn() + Send + 'static {
        let hwnd = self.hwnd as usize;
        move || unsafe {
            PostMessageW(hwnd as HWND, ACTION, READY, 0);
        }
    }

    fn send(&self, id: usize, msg: u32, wp: usize, lp: isize) -> isize {
        unsafe { SendDlgItemMessageW(self.hwnd, id as i32, msg, wp, lp) }
    }

    pub fn text(&self, id: usize, text: &str) {
        unsafe {
            SetDlgItemTextW(self.hwnd, id as i32, wide(text).as_ptr());
        }
    }

    pub fn enable(&self, id: usize, enabled: bool) {
        unsafe {
            EnableWindow(GetDlgItem(self.hwnd, id as i32), enabled.into());
        }
    }

    pub fn cue(&self, text: &str) {
        self.send(QUERY, EM_SETCUEBANNER, 1, wide(text).as_ptr() as isize);
    }

    pub fn query(&self) -> String {
        let mut buf = [0; 4097];
        let n =
            unsafe { GetDlgItemTextW(self.hwnd, QUERY as i32, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n as usize])
    }

    pub fn source(&self) -> Source {
        match self.send(SOURCE, CB_GETCURSEL, 0, 0) {
            1 => Source::Search,
            2 => Source::Popular,
            3 => Source::Tag,
            _ => Source::Local,
        }
    }

    pub fn set_source(&self, index: usize) {
        self.send(SOURCE, CB_SETCURSEL, index, 0);
    }
    pub fn selected(&self) -> Option<usize> {
        self.send(LIST, LB_GETCURSEL, 0, 0).try_into().ok()
    }
    pub fn select(&self, index: usize) {
        self.send(LIST, LB_SETCURSEL, index, 0);
    }

    pub fn populate(&self, songs: &[Song]) -> Result<()> {
        self.send(LIST, LB_RESETCONTENT, 0, 0);
        for (index, song) in songs.iter().enumerate() {
            let label = wide(&song.label());
            ensure!(
                self.send(LIST, LB_ADDSTRING, 0, label.as_ptr() as isize) == index as isize,
                "could not display music results"
            );
        }
        self.select(0);
        Ok(())
    }

    pub fn menu(&self, items: &[(usize, &str)]) -> usize {
        unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return 0;
            }
            for &(id, text) in items {
                let flags = if id == 0 { MF_SEPARATOR } else { MF_STRING };
                AppendMenuW(menu, flags, id, wide(text).as_ptr());
            }
            let mut point = POINT::default();
            GetCursorPos(&mut point);
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                point.x,
                point.y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            id as usize
        }
    }

    pub fn choose_folder(&self) -> Result<Option<PathBuf>> {
        let title = wide(tr("Choose a local music folder", "选择本地音乐目录"));
        let mut display = [0; MAX_PATH as usize];
        let info = BROWSEINFOW {
            hwndOwner: self.hwnd,
            pszDisplayName: display.as_mut_ptr(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_EDITBOX | BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
            ..Default::default()
        };
        unsafe {
            let item = SHBrowseForFolderW(&info);
            if item.is_null() {
                return Ok(None);
            }
            let mut buf = vec![0; 32768];
            let ok = SHGetPathFromIDListEx(item, buf.as_mut_ptr(), buf.len() as u32, 0);
            CoTaskMemFree(item.cast());
            ensure!(ok != 0, "choose a file system folder");
            let end = buf
                .iter()
                .position(|&x| x == 0)
                .context("invalid folder path")?;
            Ok(Some(std::ffi::OsString::from_wide(&buf[..end]).into()))
        }
    }
}
