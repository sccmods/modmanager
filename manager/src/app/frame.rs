//! Frame clock: motion is placed at the time a frame will be on screen (the next DWM vblank), not
//! when it happens to be built, so every displayed frame moves by an even step. The pacer draws
//! moving frames on every `d`-th refresh, `d` being the smallest that frames finish in. Also the
//! optional frame log (SCCModManager.ini [Debug] FrameLog=1, written to scripts\.log\).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, EntityId, Window};

use windows_sys::Win32::Graphics::Dwm::{DwmGetCompositionTimingInfo, DWM_TIMING_INFO};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

const FALLBACK: Duration = Duration::from_micros(16_667);

#[derive(Clone, Copy)]
pub(super) struct Frame {
    /// When this frame reaches the screen.
    pub at: Instant,
    /// The display's refresh period.
    pub period: Duration,
    /// Device pixels per logical pixel.
    pub scale: f32,
}

impl Frame {
    pub(super) fn next(scale: f32) -> Self {
        let now = Instant::now();
        vblank_after_now().map_or(Frame { at: now, period: FALLBACK, scale }, |(wait, period)| Frame { at: now + wait, period, scale })
    }
}

/// (time to the next vblank, refresh period), from DWM's timing.
fn vblank_after_now() -> Option<(Duration, Duration)> {
    // SAFETY: the struct is plain data with cbSize set; both QPC calls write one i64.
    let (t, now, freq) = unsafe {
        let mut t: DWM_TIMING_INFO = std::mem::zeroed();
        t.cbSize = size_of::<DWM_TIMING_INFO>() as u32;
        if DwmGetCompositionTimingInfo(std::ptr::null_mut(), &mut t) < 0 {
            return None;
        }
        let (mut now, mut freq) = (0i64, 0i64);
        QueryPerformanceCounter(&mut now);
        QueryPerformanceFrequency(&mut freq);
        (t, now, freq)
    };
    if freq <= 0 {
        return None;
    }
    let freq = freq as u64;
    let mut period = t.qpcRefreshPeriod;
    // Impossibly short periods have been seen: use the refresh rate instead.
    if period < freq / 1000 {
        let r = t.rateRefresh;
        if r.uiNumerator == 0 {
            return None;
        }
        period = freq * r.uiDenominator as u64 / r.uiNumerator as u64;
    }
    if period < freq / 1000 || period > freq / 20 {
        return None;
    }
    let (now, vb, p) = (now as i128, t.qpcVBlank as i128, period as i128);
    let next = vb + ((now - vb).div_euclid(p) + 1) * p;
    let ns = |ticks: i128| Duration::from_nanos((ticks * 1_000_000_000 / freq as i128) as u64);
    Some((ns(next - now), ns(p)))
}

/// Most refreshes per frame.
const MAX_D: u32 = 4;

/// Frame cadence while something moves. An even 82 fps (every 2nd refresh at 165 Hz) looks
/// smoother than 110 fps that alternates between one and two refreshes per frame.
#[derive(Default)]
pub(super) struct Pace {
    st: Rc<RefCell<PaceState>>,
}

#[derive(Default)]
struct PaceState {
    d: u32,
    /// Refreshes the last frames needed, newest last.
    need: Vec<u32>,
}

impl Pace {
    pub(super) fn d(&self) -> u32 {
        self.st.borrow().d.max(1)
    }

    /// Asks for the next moving frame, `d` refreshes from now. `start` is when this frame began.
    /// The first refresh after it tells how long the frame took (it runs late if the frame did).
    pub(super) fn next(&self, window: &mut Window, view: EntityId, start: Instant, period: Duration) {
        let st = self.st.clone();
        let d = self.d();
        window.on_next_frame(move |window, cx| {
            st.borrow_mut().took(start.elapsed(), period);
            wait(window, cx, d - 1, view);
        });
    }
}

/// Redraws `view` after `n` more refreshes.
fn wait(window: &mut Window, cx: &mut App, n: u32, view: EntityId) {
    if n == 0 {
        cx.notify(view);
    } else {
        window.on_next_frame(move |window, cx| wait(window, cx, n - 1, view));
    }
}

impl PaceState {
    fn took(&mut self, t: Duration, period: Duration) {
        // A frame that fits ends before the next refresh, which then runs on time: up to one
        // period plus the refresh-to-frame delay. One that overran runs it late, when it ends.
        let r = t.as_secs_f32() / period.as_secs_f32().max(1e-4);
        let need = if r < 1.25 { 1 } else { (r.ceil() as u32).clamp(1, MAX_D) };
        self.need.push(need);
        if self.need.len() > 12 {
            self.need.remove(0);
        }
        let d = self.d.max(1);
        let recent = &self.need[self.need.len().saturating_sub(6)..];
        // Up at once when 2 of the last 6 frames ran over; down after 12 frames with room.
        if recent.iter().filter(|&&n| n > d).count() >= 2 {
            self.d = recent.iter().copied().max().unwrap_or(d);
            self.need.clear();
        } else if d > 1 && self.need.len() == 12 && self.need.iter().all(|&n| n < d) {
            self.d = d - 1;
            self.need.clear();
        }
    }
}

/// SCCModManager.ini [Debug] FrameLog=1.
pub(super) fn log_wanted() -> bool {
    let f = super::picker::settings_path().and_then(|p| crate::ini::IniFile::load_utf8(&p).ok());
    f.as_ref().and_then(|f| f.get("Debug", "FrameLog")).is_some_and(|v| v.trim() == "1")
}

/// Appends a line to scripts\.log\SCCModManager-frames.log (best effort).
pub(super) fn append_log(scripts: &std::path::Path, line: &str) {
    use std::io::Write;
    let dir = scripts.join(".log");
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("SCCModManager-frames.log")) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Frame pacing while something scrolls: frames that missed their vblank and the slowest builds.
#[derive(Default)]
pub(super) struct Stats {
    on: bool,
    started: Option<Instant>,
    last: Option<Instant>,
    period: Duration,
    frames: u32,
    late: u32,
    worst_gap: Duration,
    worst_build: Duration,
    gap_sum: Duration,
    gaps: u32,
    d: u32,
}

impl Stats {
    pub(super) fn new(on: bool) -> Self {
        Stats { on, ..Default::default() }
    }

    pub(super) fn record(&mut self, f: Frame, moving: bool, build: Duration, d: u32) {
        if !self.on {
            return;
        }
        self.started.get_or_insert_with(Instant::now);
        if !moving {
            self.last = None;
            return;
        }
        self.period = f.period;
        self.d = d;
        self.frames += 1;
        self.worst_build = self.worst_build.max(build);
        if let Some(l) = self.last {
            let gap = f.at.saturating_duration_since(l);
            if gap > f.period * (2 * d + 1) / 2 {
                self.late += 1;
            }
            self.worst_gap = self.worst_gap.max(gap);
            self.gap_sum += gap;
            self.gaps += 1;
        }
        self.last = Some(f.at);
    }

    /// One line for the log since the last call, if anything scrolled.
    pub(super) fn take_line(&mut self) -> Option<String> {
        if self.frames == 0 {
            return None;
        }
        let ms = |d: Duration| d.as_secs_f32() * 1000.;
        let line = format!(
            "{:>6.1}s {:>3.0}Hz /{} {:>3.0} fps frames {:>3} late {:>2} worst gap {:>5.1}ms worst build {:>5.2}ms\r\n",
            self.started.map_or(0., |s| s.elapsed().as_secs_f32()),
            1. / self.period.as_secs_f32().max(1e-6),
            self.d,
            self.gaps as f32 / self.gap_sum.as_secs_f32().max(1e-6),
            self.frames,
            self.late,
            ms(self.worst_gap),
            ms(self.worst_build),
        );
        (self.frames, self.late, self.worst_gap, self.worst_build) = (0, 0, Duration::ZERO, Duration::ZERO);
        (self.gap_sum, self.gaps) = (Duration::ZERO, 0);
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_vblank_is_within_one_period() {
        // No desktop composition (e.g. a service session): nothing to check.
        let Some((wait, period)) = vblank_after_now() else { return };
        assert!(period >= Duration::from_millis(1) && period <= Duration::from_millis(50), "{period:?}");
        assert!(wait <= period, "{wait:?} > {period:?}");
        // DWM can revise its phase between calls. Check each prediction against
        // its own sample instead of assuming two estimates share one timeline.
        let before = Instant::now();
        let frame = Frame::next(1.);
        let after = Instant::now();
        assert!(frame.at >= before && frame.at <= after + frame.period);
    }
}
