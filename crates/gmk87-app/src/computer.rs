//! What the app asks Windows about the computer: idle time, processor and memory use.

use std::time::{Duration, Instant};

/// Time since the last key, click or mouse movement, in any program.
#[cfg(windows)]
pub fn idle() -> Duration {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `info` is a valid struct with its size filled in.
    let ticks = unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return Duration::ZERO;
        }
        GetTickCount()
    };
    // The counter wraps every 49 days.
    Duration::from_millis(u64::from(ticks.wrapping_sub(info.dwTime)))
}

#[cfg(not(windows))]
pub fn idle() -> Duration {
    Duration::ZERO
}

/// Percentages, 0 to 100.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Load {
    pub cpu: u8,
    pub memory: u8,
}

/// The processor's use is measured between two readings.
#[derive(Default)]
pub struct Meter {
    last: Option<(u64, u64)>,
    read: Option<Instant>,
    load: Load,
}

impl Meter {
    /// Reads again at most once a second.
    pub fn load(&mut self) -> Load {
        let fresh = |t: Instant| t.elapsed() < Duration::from_millis(900);
        if self.read.is_some_and(fresh) {
            return self.load;
        }
        self.read = Some(Instant::now());
        if let Some(now) = times() {
            if let Some(cpu) = self.last.and_then(|was| busy(was, now)) {
                self.load.cpu = cpu;
            }
            self.last = Some(now);
        }
        self.load.memory = memory().unwrap_or(self.load.memory);
        self.load
    }
}

/// From two readings of (idle, total) time.
fn busy(was: (u64, u64), now: (u64, u64)) -> Option<u8> {
    let total = now.1.checked_sub(was.1).filter(|&t| t > 0)?;
    let idle = now.0.saturating_sub(was.0).min(total);
    Some(((total - idle) * 100 / total) as u8)
}

#[cfg(windows)]
fn times() -> Option<(u64, u64)> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    let zero = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    // SAFETY: three valid pointers to local structs.
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0;
    let value = |t: FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    // Kernel time already includes the idle time.
    ok.then(|| (value(idle), value(kernel) + value(user)))
}

#[cfg(windows)]
fn memory() -> Option<u8> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain struct of integers; its size is filled in before the call.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut status) != 0).then(|| status.dwMemoryLoad.min(100) as u8)
    }
}

#[cfg(not(windows))]
fn times() -> Option<(u64, u64)> {
    None
}

#[cfg(not(windows))]
fn memory() -> Option<u8> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processor_use_comes_from_the_difference() {
        assert_eq!(busy((100, 200), (150, 300)), Some(50));
        assert_eq!(busy((100, 200), (100, 300)), Some(100));
        assert_eq!(busy((100, 200), (100, 200)), None, "no time passed");
        assert_eq!(busy((100, 200), (900, 300)), Some(0));
    }

    #[test]
    fn the_first_reading_is_already_valid() {
        let load = Meter::default().load();
        assert!(load.cpu <= 100 && load.memory <= 100);
    }
}
