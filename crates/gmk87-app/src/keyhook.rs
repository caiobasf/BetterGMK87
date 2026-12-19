//! Keys pressed on the real keyboard, for the key test: a Windows keyboard hook
//! (`WH_KEYBOARD_LL`), enabled only while the test page is open. It reads the scan code,
//! which does not depend on the layout (ABNT2, US...), and translates it to the HID code the
//! firmware uses. In test mode, with the app window focused, it swallows the keys so Windows
//! does not react (Win, Alt+Tab, volume, Print).
//!
//! With the app focused, the hook only hears keys if the keyboard is not registered for raw
//! input in this process (winit registers it): see `drop_raw_keyboard`.
//!
//! The hook procedure never waits on anything: Windows silently removes a low-level hook that
//! answers late. So the procedure only hands the key to a relay thread, which stores it and
//! asks for a repaint. If the hook dies anyway, [`heard`] stops counting and the page
//! reinstalls it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};

use eframe::egui;

/// A key pressed (`down`) or released, already as a HID code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyEvent {
    pub hid: u16,
    pub down: bool,
}

/// HID code from the scan code (set 1) and the extended-key bit.
pub fn hid_from_scan(scan: u32, extended: bool) -> Option<u16> {
    let code = match (extended, scan) {
        (false, 0x01) => 0x29,
        (false, 0x02..=0x0B) => 0x1E + (scan - 0x02) as u16,
        (false, 0x0C) => 0x2D,
        (false, 0x0D) => 0x2E,
        (false, 0x0E) => 0x2A,
        (false, 0x0F) => 0x2B,
        (false, 0x10) => 0x14,
        (false, 0x11) => 0x1A,
        (false, 0x12) => 0x08,
        (false, 0x13) => 0x15,
        (false, 0x14) => 0x17,
        (false, 0x15) => 0x1C,
        (false, 0x16) => 0x18,
        (false, 0x17) => 0x0C,
        (false, 0x18) => 0x12,
        (false, 0x19) => 0x13,
        (false, 0x1A) => 0x2F,
        (false, 0x1B) => 0x30,
        (false, 0x1C) => 0x28,
        (false, 0x1D) => 0xE0,
        (true, 0x1D) => 0xE4,
        (false, 0x1E) => 0x04,
        (false, 0x1F) => 0x16,
        (false, 0x20) => 0x07,
        (false, 0x21) => 0x09,
        (false, 0x22) => 0x0A,
        (false, 0x23) => 0x0B,
        (false, 0x24) => 0x0D,
        (false, 0x25) => 0x0E,
        (false, 0x26) => 0x0F,
        (false, 0x27) => 0x33,
        (false, 0x28) => 0x34,
        (false, 0x29) => 0x35,
        (false, 0x2A) => 0xE1,
        (false, 0x2B) => 0x31,
        (false, 0x2C) => 0x1D,
        (false, 0x2D) => 0x1B,
        (false, 0x2E) => 0x06,
        (false, 0x2F) => 0x19,
        (false, 0x30) => 0x05,
        (false, 0x31) => 0x11,
        (false, 0x32) => 0x10,
        (false, 0x33) => 0x36,
        (false, 0x34) => 0x37,
        (false, 0x35) => 0x38,
        (false, 0x36) => 0xE5,
        (true, 0x37) => 0x46,
        (false, 0x38) => 0xE2,
        (true, 0x38) => 0xE6,
        (false, 0x39) => 0x2C,
        (false, 0x3A) => 0x39,
        (false, 0x3B..=0x44) => 0x3A + (scan - 0x3B) as u16,
        (false, 0x46) => 0x47,
        (false, 0x56) => 0x64,
        (false, 0x57) => 0x44,
        (false, 0x58) => 0x45,
        (false, 0x73) => 0x87,
        (true, 0x47) => 0x4A,
        (true, 0x48) => 0x52,
        (true, 0x49) => 0x4B,
        (true, 0x4B) => 0x50,
        (true, 0x4D) => 0x4F,
        (true, 0x4F) => 0x4D,
        (true, 0x50) => 0x51,
        (true, 0x51) => 0x4E,
        (true, 0x52) => 0x49,
        (true, 0x53) => 0x4C,
        (true, 0x5B) => 0xE3,
        (true, 0x5C) => 0xE7,
        (true, 0x5D) => 0x65,
        _ => return None,
    };
    Some(code)
}

/// Media keys arrive without a useful scan code: use the Windows virtual-key code instead.
fn hid_from_vk(vk: u32) -> Option<u16> {
    Some(match vk {
        0xAD => 0xA8, // mute
        0xAE => 0xAA, // volume -
        0xAF => 0xA9, // volume +
        0xB0 => 0xAB, // next
        0xB1 => 0xAC, // previous
        0xB2 => 0xAD, // stop
        0xB3 => 0xAE, // play/pause
        _ => return None,
    })
}

static EVENTS: Mutex<Vec<KeyEvent>> = Mutex::new(Vec::new());
static CTX: Mutex<Option<egui::Context>> = Mutex::new(None);
static SWALLOW: AtomicBool = AtomicBool::new(false);
/// Keys the hook has seen since the app started (to tell whether it is still alive).
static HEARD: AtomicU64 = AtomicU64::new(0);
/// Hook procedure -> relay thread.
static RELAY: OnceLock<Sender<KeyEvent>> = OnceLock::new();

/// Starts the relay thread once: it receives the keys from the hook, stores them and asks the
/// window for a repaint. Waiting here (on egui's lock) does not delay the hook.
fn relay() -> &'static Sender<KeyEvent> {
    RELAY.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<KeyEvent>();
        let spawned = std::thread::Builder::new()
            .name("teclas-repasse".into())
            .spawn(move || {
                for event in rx {
                    if let Ok(mut events) = EVENTS.lock() {
                        events.push(event);
                    }
                    let ctx = CTX.lock().ok().and_then(|c| c.clone());
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(e) = spawned {
            tracing::warn!(error = %e, "sem a thread de repasse das teclas");
        }
        tx
    })
}

/// How many keys the hook has seen so far (any key, pressed or released).
pub fn heard() -> u64 {
    HEARD.load(Ordering::Relaxed)
}

/// Swallows the keys (Windows does not receive them) while the app window is focused.
pub fn set_swallow(on: bool) {
    SWALLOW.store(on, Ordering::Relaxed);
}

/// Keys since the last call.
pub fn drain() -> Vec<KeyEvent> {
    EVENTS
        .lock()
        .map(|mut e| std::mem::take(&mut *e))
        .unwrap_or_default()
}

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicU32, Ordering};

    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT,
        LLKHF_EXTENDED, LLKHF_INJECTED, LLKHF_UP, MSG, WH_KEYBOARD_LL, WM_QUIT,
    };

    use super::{hid_from_scan, hid_from_vk, KeyEvent, HEARD, RELAY, SWALLOW};

    /// Hook thread (0: off).
    static THREAD: AtomicU32 = AtomicU32::new(0);

    fn app_in_focus() -> bool {
        let mut pid = 0u32;
        // SAFETY: calls hold no pointers; `pid` lives until the end.
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null() {
                return false;
            }
            GetWindowThreadProcessId(window, &mut pid);
            pid == GetCurrentProcessId()
        }
    }

    unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            // SAFETY: with HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT in `lparam`.
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            // Any call shows the hook is alive, injected keys included.
            HEARD.fetch_add(1, Ordering::Relaxed);
            // The fake Ctrl that AltGr sends (code 0x21D) and keys injected by programs are
            // left out. Media keys (the knob) are the exception: Windows itself generates them
            // from the keyboard's consumer-control interface, marked as injected.
            let media = hid_from_vk(info.vkCode);
            let injected = info.flags & LLKHF_INJECTED != 0;
            let fake = info.scanCode & 0x200 != 0 || (injected && media.is_none());
            if !fake {
                let extended = info.flags & LLKHF_EXTENDED != 0;
                let hid = media.or_else(|| hid_from_scan(info.scanCode, extended));
                if let (Some(hid), Some(relay)) = (hid, RELAY.get()) {
                    let down = info.flags & LLKHF_UP == 0;
                    // Never blocks: the channel has no limit.
                    let _ = relay.send(KeyEvent { hid, down });
                }
            }
            if SWALLOW.load(Ordering::Relaxed) && app_in_focus() {
                return 1;
            }
        }
        // SAFETY: forwards the event as the hook documentation prescribes.
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
    }

    /// winit registers the keyboard for raw input (`WM_INPUT`, only for `DeviceEvent::Key`,
    /// which egui does not use). While a window of a process with that registration is
    /// focused, Windows does not call the process's own low-level hook: the keys only reached
    /// the hook with the app in the background. Removing the keyboard registration (the
    /// mouse one stays) brings them back. Tested on Windows 11 with a bare window: with the
    /// registration the hook heard nothing while focused, without it every key.
    fn drop_raw_keyboard() {
        use windows_sys::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
        let device = RAWINPUTDEVICE {
            usUsagePage: 0x01, // generic desktop
            usUsage: 0x06,     // keyboard
            dwFlags: RIDEV_REMOVE,
            hwndTarget: std::ptr::null_mut(),
        };
        // SAFETY: one valid RAWINPUTDEVICE and its size; RIDEV_REMOVE takes a null target.
        let ok = unsafe {
            RegisterRawInputDevices(&device, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
        };
        if ok == 0 {
            tracing::warn!(
                error = %std::io::Error::last_os_error(),
                "não deu para tirar o teclado do raw input; com o app em foco o gancho pode não ouvir"
            );
        }
    }

    /// Installs the hook on a dedicated thread that only waits for keys, so it never waits on
    /// the window thread.
    pub fn start() -> Result<(), String> {
        if THREAD.load(Ordering::Relaxed) != 0 {
            return Ok(());
        }
        drop_raw_keyboard();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("gancho-teclas".into())
            .spawn(move || {
                // SAFETY: global low-level hook, created and removed on this thread.
                let hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), std::ptr::null_mut(), 0)
                };
                if hook.is_null() {
                    let _ = tx.send(Err(std::io::Error::last_os_error().to_string()));
                    return;
                }
                // SAFETY: only reads the current thread's id.
                let _ = tx.send(Ok(unsafe { GetCurrentThreadId() }));
                // SAFETY: `msg` is a zeroed MSG that Windows fills in; the loop ends on WM_QUIT.
                unsafe {
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    UnhookWindowsHookEx(hook);
                }
            })
            .map_err(|e| e.to_string())?;
        let thread = rx
            .recv()
            .map_err(|_| "a thread do gancho parou".to_string())??;
        THREAD.store(thread, Ordering::Relaxed);
        Ok(())
    }

    pub fn stop() {
        let thread = THREAD.swap(0, Ordering::Relaxed);
        if thread != 0 {
            // SAFETY: only posts a message to the hook thread, which then exits.
            unsafe {
                PostThreadMessageW(thread, WM_QUIT, 0, 0);
            }
        }
    }
}

/// Installs the hook (on its own thread).
pub fn start(ctx: &egui::Context) -> Result<(), String> {
    if let Ok(mut c) = CTX.lock() {
        *c = Some(ctx.clone());
    }
    relay();
    #[cfg(windows)]
    {
        imp::start()
    }
    #[cfg(not(windows))]
    {
        Err("só no Windows".into())
    }
}

/// Installs the hook again, keeping the swallow choice and the keys not read yet. For when
/// Windows removed it without notice.
pub fn restart(ctx: &egui::Context) -> Result<(), String> {
    #[cfg(windows)]
    imp::stop();
    start(ctx)
}

/// Removes the hook and stops swallowing keys.
pub fn stop() {
    set_swallow(false);
    #[cfg(windows)]
    imp::stop();
    drain();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_codes_become_hid_codes() {
        assert_eq!(hid_from_scan(0x1E, false), Some(0x04)); // A
        assert_eq!(hid_from_scan(0x0B, false), Some(0x27)); // 0
        assert_eq!(hid_from_scan(0x1D, true), Some(0xE4)); // right Ctrl
        assert_eq!(hid_from_scan(0x48, true), Some(0x52)); // up arrow
        assert_eq!(hid_from_scan(0x37, true), Some(0x46)); // Print Screen
        assert_eq!(hid_from_scan(0x58, false), Some(0x45)); // F12
        assert_eq!(hid_from_scan(0x48, false), None); // numpad 8
        assert_eq!(hid_from_vk(0xAF), Some(0xA9));
    }

    #[test]
    fn every_factory_key_can_be_heard() {
        // Every factory function of the drawn keys, except Fn, has a scan code.
        let heard: Vec<u16> = (0..0x80u32)
            .flat_map(|s| [hid_from_scan(s, false), hid_from_scan(s, true)])
            .flatten()
            .chain([0xA8, 0xA9, 0xAA])
            .collect();
        for key in crate::board::keys() {
            let code = crate::keycodes::FACTORY[usize::from(key.position)];
            if key.position == crate::board::FN {
                continue;
            }
            assert!(
                heard.contains(&code),
                "posição {} ({code:#x})",
                key.position
            );
        }
    }
}
