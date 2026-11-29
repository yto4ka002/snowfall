use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    CreateWaitableTimerExW, SetWaitableTimer, Sleep, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, INFINITE, TIMER_ALL_ACCESS,
};
use windows::Win32::UI::WindowsAndMessaging::*;

fn utf16_eq_ascii(slice: &[u16], ascii: &[u8]) -> bool {
    if slice.len() != ascii.len() {
        return false;
    }
    for (&u, &a) in slice.iter().zip(ascii.iter()) {
        if u != a as u16 {
            return false;
        }
    }
    true
}

pub struct PerformanceManager {
    freq: i64,
    last_frame_counter: i64,
    target_frame_time_sec: f64,
    pub delta_time: f32,
    pub is_fullscreen_app_active: bool,
    pub is_screen_locked: bool,
    last_fullscreen_check: Instant,
    wait_timer: Option<HANDLE>,
}

impl PerformanceManager {
    pub fn new(target_fps: u32) -> Self {
        let mut freq = 0i64;
        let mut counter = 0i64;
        let wait_timer = unsafe {
            let _ = QueryPerformanceFrequency(&mut freq);
            let _ = QueryPerformanceCounter(&mut counter);
            CreateWaitableTimerExW(
                None,
                None,
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                TIMER_ALL_ACCESS.0,
            )
            .ok()
        };
        let fps = if target_fps == 30 { 30.0 } else { 60.0 };
        Self {
            freq,
            last_frame_counter: counter,
            target_frame_time_sec: 1.0 / fps,
            delta_time: (1.0 / fps) as f32,
            is_fullscreen_app_active: false,
            is_screen_locked: false,
            last_fullscreen_check: Instant::now() - std::time::Duration::from_secs(10),
            wait_timer,
        }
    }

    pub fn set_target_fps(&mut self, fps: u32) {
        let fps_f = if fps == 30 { 30.0 } else { 60.0 };
        self.target_frame_time_sec = 1.0 / fps_f;
    }

    pub fn check_system_state(&mut self, our_hwnd: HWND, pause_on_fullscreen: bool) {
        let now = Instant::now();
        if now.duration_since(self.last_fullscreen_check).as_millis() < 400 {
            return;
        }
        self.last_fullscreen_check = now;

        unsafe {
            let fg_hwnd = GetForegroundWindow();
            if fg_hwnd.0.is_null() {
                self.is_screen_locked = false;
                self.is_fullscreen_app_active = false;
                return;
            }

            if fg_hwnd == our_hwnd {
                self.is_fullscreen_app_active = false;
                return;
            }

            if pause_on_fullscreen {
                let mut rect = RECT::default();
                if GetWindowRect(fg_hwnd, &mut rect).is_ok() {
                    let screen_w = GetSystemMetrics(SM_CXSCREEN);
                    let screen_h = GetSystemMetrics(SM_CYSCREEN);

                    let class_name_buf = &mut [0u16; 64];
                    let len = GetClassNameW(fg_hwnd, class_name_buf) as usize;
                    let cls = &class_name_buf[..len.min(64)];

                    if !utf16_eq_ascii(cls, b"Progman")
                        && !utf16_eq_ascii(cls, b"WorkerW")
                        && !utf16_eq_ascii(cls, b"Shell_TrayWnd")
                    {
                        let win_w = rect.right - rect.left;
                        let win_h = rect.bottom - rect.top;
                        if rect.left <= 0 && rect.top <= 0 && win_w >= screen_w && win_h >= screen_h {
                            self.is_fullscreen_app_active = true;
                            return;
                        }
                    }
                }
            }
            self.is_fullscreen_app_active = false;
        }
    }

    pub fn begin_frame(&mut self) -> f32 {
        let mut current_counter = 0i64;
        unsafe {
            let _ = QueryPerformanceCounter(&mut current_counter);
        }

        let elapsed = (current_counter - self.last_frame_counter) as f64 / self.freq as f64;
        self.delta_time = elapsed.clamp(0.002, 0.05) as f32;
        self.last_frame_counter = current_counter;
        self.delta_time
    }

    pub fn end_frame_and_throttle(&mut self) {
        let mut now = 0i64;
        unsafe {
            let _ = QueryPerformanceCounter(&mut now);
        }
        let elapsed_sec = (now - self.last_frame_counter) as f64 / self.freq as f64;
        let remaining_sec = self.target_frame_time_sec - elapsed_sec;

        // Sleep if Present() returned early (e.g. 144Hz+ display, VRR, or DComp non-blocking swap)
        if remaining_sec > 0.0015 {
            let sleep_sec = remaining_sec - 0.0005;
            if let Some(timer) = self.wait_timer {
                // Relative interval in 100-nanosecond units (negative)
                let due_time = -((sleep_sec * 10_000_000.0) as i64).max(1);
                unsafe {
                    if SetWaitableTimer(timer, &due_time, 0, None, None, false).is_ok() {
                        WaitForSingleObject(timer, INFINITE);
                        return;
                    }
                }
            }
            let ms = (sleep_sec * 1000.0) as u32;
            if ms >= 1 {
                unsafe {
                    Sleep(ms);
                }
            }
        }
    }
}

impl Drop for PerformanceManager {
    fn drop(&mut self) {
        if let Some(timer) = self.wait_timer {
            unsafe {
                let _ = CloseHandle(timer);
            }
        }
    }
}
