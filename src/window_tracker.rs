use std::collections::{HashMap, VecDeque};
use std::time::Instant;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug)]
pub struct SurfaceSegment {
    pub hwnd: isize,
    pub x1: f32,
    pub x2: f32,
    pub y: f32,
}

#[derive(Clone, Debug)]
pub struct WindowRecord {
    pub hwnd: isize,
    pub rect: RECT,
    pub delta_x: f32,
    pub delta_y: f32,
    pub is_moving: bool,
    pub shake_triggered: bool,
    pub shake_intensity: f32,
    pub shake_velocity_x: f32,
    pub shake_velocity_y: f32,
    pub visible_segments: Vec<SurfaceSegment>,

    recent_samples: VecDeque<(Instant, f32, f32)>,
    last_shake_time: Instant,
    pub updated_this_tick: bool,
}

impl WindowRecord {
    pub fn new(hwnd: isize, rect: RECT) -> Self {
        let mut samples = VecDeque::with_capacity(16);
        samples.push_back((Instant::now(), rect.left as f32, rect.top as f32));
        Self {
            hwnd,
            rect,
            delta_x: 0.0,
            delta_y: 0.0,
            is_moving: false,
            shake_triggered: false,
            shake_intensity: 0.0,
            shake_velocity_x: 0.0,
            shake_velocity_y: 0.0,
            visible_segments: Vec::new(),
            recent_samples: samples,
            last_shake_time: Instant::now() - std::time::Duration::from_secs(5),
            updated_this_tick: true,
        }
    }

    pub fn update_position(&mut self, new_rect: RECT, sensitivity: f32) {
        let now = Instant::now();
        let cur_x = new_rect.left as f32;
        let cur_y = new_rect.top as f32;

        self.delta_x = cur_x - self.rect.left as f32;
        self.delta_y = cur_y - self.rect.top as f32;
        self.rect = new_rect;
        self.is_moving = self.delta_x.abs() > 0.5 || self.delta_y.abs() > 0.5;

        self.recent_samples.push_back((now, cur_x, cur_y));

        while let Some(&(t, _, _)) = self.recent_samples.front() {
            if now.duration_since(t).as_millis() > 320 {
                self.recent_samples.pop_front();
            } else {
                break;
            }
        }

        self.shake_triggered = false;
        self.shake_intensity = 0.0;

        if self.recent_samples.len() >= 3 {
            let oldest = self.recent_samples.front().unwrap().0;
            let time_span_sec = now.duration_since(oldest).as_secs_f32();

            if time_span_sec >= 0.04 {
                let mut reversals_x = 0;
                let mut reversals_y = 0;
                let mut current_dir_x = 0i32;
                let mut accum_dist_x = 0.0f32;
                let mut current_dir_y = 0i32;
                let mut accum_dist_y = 0.0f32;
                let mut total_traveled_x = 0.0f32;
                let mut total_traveled_y = 0.0f32;
                let mut max_speed = 0.0f32;
                let mut peak_vx = 0.0f32;
                let mut peak_vy = 0.0f32;

                for i in 1..self.recent_samples.len() {
                    let dt = self.recent_samples[i]
                        .0
                        .duration_since(self.recent_samples[i - 1].0)
                        .as_secs_f32();
                    if dt > 0.0005 {
                        let dx = self.recent_samples[i].1 - self.recent_samples[i - 1].1;
                        let dy = self.recent_samples[i].2 - self.recent_samples[i - 1].2;
                        let vx = dx / dt;
                        let vy = dy / dt;
                        let speed = (vx * vx + vy * vy).sqrt();
                        if speed > max_speed {
                            max_speed = speed;
                            peak_vx = vx;
                            peak_vy = vy;
                        }
                        total_traveled_x += dx.abs();
                        total_traveled_y += dy.abs();

                        // Direction tracking in X: resilient to deceleration frames
                        if dx.abs() > 1.0 {
                            let dir = if dx > 0.0 { 1 } else { -1 };
                            if current_dir_x == 0 {
                                current_dir_x = dir;
                                accum_dist_x = dx.abs();
                            } else if current_dir_x == dir {
                                accum_dist_x += dx.abs();
                            } else {
                                if accum_dist_x >= 4.0 {
                                    reversals_x += 1;
                                }
                                current_dir_x = dir;
                                accum_dist_x = dx.abs();
                            }
                        }

                        // Direction tracking in Y: resilient to deceleration frames
                        if dy.abs() > 1.0 {
                            let dir = if dy > 0.0 { 1 } else { -1 };
                            if current_dir_y == 0 {
                                current_dir_y = dir;
                                accum_dist_y = dy.abs();
                            } else if current_dir_y == dir {
                                accum_dist_y += dy.abs();
                            } else {
                                if accum_dist_y >= 4.0 {
                                    reversals_y += 1;
                                }
                                current_dir_y = dir;
                                accum_dist_y = dy.abs();
                            }
                        }
                    }
                }

                // Shake detection threshold: responsive, intuitive, and natural
                let sens = sensitivity.clamp(0.2, 3.0);
                let speed_threshold = (220.0 / sens).clamp(110.0, 380.0);
                let min_travel = 16.0 / sens;
                let cooldown_ok = now.duration_since(self.last_shake_time).as_millis() > 120;

                let has_reversal = reversals_x >= 1 || reversals_y >= 1;
                let total_move = total_traveled_x + total_traveled_y;

                if (has_reversal || max_speed > speed_threshold * 1.25)
                    && max_speed > speed_threshold
                    && total_move > min_travel
                    && cooldown_ok
                {
                    self.shake_triggered = true;
                    self.last_shake_time = now;
                    let intensity = ((max_speed - speed_threshold) / 240.0).clamp(0.7, 1.4);
                    self.shake_intensity = intensity;

                    // Physical fling velocity based on peak shake velocity
                    self.shake_velocity_x = (peak_vx * 0.40).clamp(-450.0, 450.0);
                    self.shake_velocity_y = (peak_vy * 0.40).clamp(-300.0, 80.0) - 50.0;
                }
            }
        }
    }
}

fn utf16_contains_ignore_ascii_case(haystack: &[u16], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    for start in 0..=(haystack.len() - needle.len()) {
        let mut matched = true;
        for (i, &nb) in needle.iter().enumerate() {
            let ch = haystack[start + i];
            let c_lower = if ch >= b'A' as u16 && ch <= b'Z' as u16 {
                ch + 32
            } else {
                ch
            };
            if c_lower != nb as u16 {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

struct TrackedEnumEntry {
    hwnd: HWND,
    raw_rect: RECT,
    dwm_rect: RECT,
    is_maximized: bool,
}

pub struct WindowTracker {
    pub tracked_windows: HashMap<isize, WindowRecord>,
    pub all_visible_surfaces: Vec<SurfaceSegment>,
    pub surfaces_dirty: bool,
    our_hwnd: HWND,
    last_full_enum: Instant,
    ordered_windows: Vec<TrackedEnumEntry>,
    occluders_work: Vec<RECT>,
    segments_work: Vec<(f32, f32)>,
    next_segs_work: Vec<(f32, f32)>,
}

impl WindowTracker {
    pub fn new(our_hwnd: HWND) -> Self {
        Self {
            tracked_windows: HashMap::new(),
            all_visible_surfaces: Vec::with_capacity(32),
            surfaces_dirty: true,
            our_hwnd,
            last_full_enum: Instant::now() - std::time::Duration::from_secs(10),
            ordered_windows: Vec::with_capacity(32),
            occluders_work: Vec::with_capacity(32),
            segments_work: Vec::with_capacity(8),
            next_segs_work: Vec::with_capacity(8),
        }
    }

    pub fn update(&mut self, shake_sensitivity: f32) {
        self.surfaces_dirty = false;
        let now = Instant::now();
        let do_full_enum = now.duration_since(self.last_full_enum).as_millis() >= 350;

        if do_full_enum {
            self.last_full_enum = now;
            self.ordered_windows.clear();

            struct EnumCtx {
                our_hwnd: HWND,
                list: *mut Vec<TrackedEnumEntry>,
            }

            unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = &*(lparam.0 as *const EnumCtx);
                if hwnd == ctx.our_hwnd {
                    return TRUE;
                }

                // Fast local win32k checks FIRST (zero DWM IPC)
                if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                    return TRUE;
                }

                let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if (ex_style & (WS_EX_TOOLWINDOW.0 as i32 | WS_EX_TRANSPARENT.0 as i32)) != 0 {
                    return TRUE;
                }

                let mut raw_rect = RECT::default();
                if GetWindowRect(hwnd, &mut raw_rect).is_err() {
                    return TRUE;
                }
                if raw_rect.right - raw_rect.left < 180
                    || raw_rect.bottom - raw_rect.top < 90
                    || raw_rect.bottom <= 0
                    || raw_rect.right <= 0
                {
                    return TRUE;
                }

                let class_name_buf = &mut [0u16; 64];
                let len = GetClassNameW(hwnd, class_name_buf) as usize;
                let cls = &class_name_buf[..len.min(64)];

                if utf16_contains_ignore_ascii_case(cls, b"shell_traywnd")
                    || utf16_contains_ignore_ascii_case(cls, b"shell_secondarytraywnd")
                    || utf16_contains_ignore_ascii_case(cls, b"progman")
                    || utf16_contains_ignore_ascii_case(cls, b"workerw")
                    || utf16_contains_ignore_ascii_case(cls, b"corewindow")
                    || utf16_contains_ignore_ascii_case(cls, b"xamlexplorer")
                    || utf16_contains_ignore_ascii_case(cls, b"overflow")
                    || utf16_contains_ignore_ascii_case(cls, b"snowfall")
                    || utf16_contains_ignore_ascii_case(cls, b"taskview")
                    || utf16_contains_ignore_ascii_case(cls, b"cortana")
                    || utf16_contains_ignore_ascii_case(cls, b"searchhost")
                {
                    return TRUE;
                }

                // Only call DWM IPC for actual qualifying visible application windows
                let mut cloaked = 0u32;
                let hr = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut _ as *mut _,
                    std::mem::size_of::<u32>() as u32,
                );
                if hr.is_ok() && cloaked != 0 {
                    return TRUE;
                }

                let mut dwm_rect = raw_rect;
                let _ = DwmGetWindowAttribute(
                    hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut dwm_rect as *mut _ as *mut _,
                    std::mem::size_of::<RECT>() as u32,
                );

                let width = dwm_rect.right - dwm_rect.left;
                let height = dwm_rect.bottom - dwm_rect.top;
                if width >= 180 && height >= 90 && dwm_rect.bottom > 0 && dwm_rect.right > 0 {
                    let is_maximized = IsZoomed(hwnd).as_bool();
                    (*ctx.list).push(TrackedEnumEntry {
                        hwnd,
                        raw_rect,
                        dwm_rect,
                        is_maximized,
                    });
                }

                TRUE
            }

            unsafe {
                let ctx = EnumCtx {
                    our_hwnd: self.our_hwnd,
                    list: &mut self.ordered_windows as *mut Vec<TrackedEnumEntry>,
                };
                let _ = EnumWindows(Some(enum_proc), LPARAM(&ctx as *const EnumCtx as isize));
            }
            self.surfaces_dirty = true;
        } else {
            // Ultra-fast 60Hz path: GetWindowRect (zero DWM IPC unless a window actually moved!)
            for entry in self.ordered_windows.iter_mut() {
                unsafe {
                    if !IsWindowVisible(entry.hwnd).as_bool() || IsIconic(entry.hwnd).as_bool() {
                        if entry.dwm_rect.right != entry.dwm_rect.left {
                            entry.dwm_rect = RECT::default();
                            entry.raw_rect = RECT::default();
                            self.surfaces_dirty = true;
                        }
                        continue;
                    }
                    let mut new_raw = RECT::default();
                    if GetWindowRect(entry.hwnd, &mut new_raw).is_ok()
                        && (new_raw.left != entry.raw_rect.left
                            || new_raw.top != entry.raw_rect.top
                            || new_raw.right != entry.raw_rect.right
                            || new_raw.bottom != entry.raw_rect.bottom)
                    {
                        if (new_raw.right - new_raw.left) != (entry.raw_rect.right - entry.raw_rect.left)
                            || (new_raw.bottom - new_raw.top) != (entry.raw_rect.bottom - entry.raw_rect.top)
                        {
                            entry.is_maximized = IsZoomed(entry.hwnd).as_bool();
                        }
                        entry.raw_rect = new_raw;
                        let mut new_dwm = new_raw;
                        let _ = DwmGetWindowAttribute(
                            entry.hwnd,
                            DWMWA_EXTENDED_FRAME_BOUNDS,
                            &mut new_dwm as *mut _ as *mut _,
                            std::mem::size_of::<RECT>() as u32,
                        );
                        entry.dwm_rect = new_dwm;
                        self.surfaces_dirty = true;
                    }
                }
            }
        }

        for record in self.tracked_windows.values_mut() {
            record.updated_this_tick = false;
            record.shake_triggered = false;
        }

        // Track position & shake detection at 60Hz for every tracked window
        for entry in &self.ordered_windows {
            let rect = entry.dwm_rect;
            if rect.right - rect.left < 180 || rect.bottom - rect.top < 90 {
                continue;
            }
            let hwnd_key = entry.hwnd.0 as isize;
            let record = self
                .tracked_windows
                .entry(hwnd_key)
                .or_insert_with(|| WindowRecord::new(hwnd_key, rect));
            record.update_position(rect, shake_sensitivity);
            record.updated_this_tick = true;
        }

        self.tracked_windows.retain(|_, record| record.updated_this_tick);

        // Only recompute Z-order clipped segments when window set or coordinates actually changed
        if !self.surfaces_dirty {
            return;
        }

        self.all_visible_surfaces.clear();
        self.occluders_work.clear();

        for entry in &self.ordered_windows {
            let rect = entry.dwm_rect;
            if rect.right - rect.left < 180 || rect.bottom - rect.top < 90 {
                continue;
            }
            let hwnd_key = entry.hwnd.0 as isize;

            let edge_y = rect.top as f32 + 1.5;
            self.segments_work.clear();
            self.segments_work.push((rect.left as f32, rect.right as f32));

            for occ in &self.occluders_work {
                if edge_y >= occ.top as f32 && edge_y <= occ.bottom as f32 {
                    let occ_x1 = occ.left as f32;
                    let occ_x2 = occ.right as f32;

                    self.next_segs_work.clear();
                    for &(s_x1, s_x2) in &self.segments_work {
                        if occ_x1 <= s_x1 && occ_x2 >= s_x2 {
                            continue;
                        } else if occ_x1 > s_x1 && occ_x2 < s_x2 {
                            self.next_segs_work.push((s_x1, occ_x1));
                            self.next_segs_work.push((occ_x2, s_x2));
                        } else if occ_x1 <= s_x1 && occ_x2 > s_x1 {
                            self.next_segs_work.push((occ_x2, s_x2));
                        } else if occ_x1 < s_x2 && occ_x2 >= s_x2 {
                            self.next_segs_work.push((s_x1, occ_x1));
                        } else {
                            self.next_segs_work.push((s_x1, s_x2));
                        }
                    }
                    std::mem::swap(&mut self.segments_work, &mut self.next_segs_work);
                }
            }

            let corner_inset = if entry.is_maximized { 0.0f32 } else { 10.0f32 };

            if let Some(record) = self.tracked_windows.get_mut(&hwnd_key) {
                record.visible_segments.clear();
                for &(orig_x1, orig_x2) in &self.segments_work {
                    let mut x1 = orig_x1;
                    let mut x2 = orig_x2;
                    if (x1 - rect.left as f32).abs() < 3.0 {
                        x1 += corner_inset;
                    }
                    if (x2 - rect.right as f32).abs() < 3.0 {
                        x2 -= corner_inset;
                    }
                    if x2 - x1 >= 24.0 {
                        let seg = SurfaceSegment {
                            hwnd: hwnd_key,
                            x1,
                            x2,
                            y: edge_y,
                        };
                        record.visible_segments.push(seg);
                        self.all_visible_surfaces.push(seg);
                    }
                }
            }

            self.occluders_work.push(rect);
        }
    }
}
