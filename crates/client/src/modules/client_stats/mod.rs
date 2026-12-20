use std::fmt::Write;

use framework::{Manifest, Module, ModuleDef};
use render::Quad;
#[cfg(not(target_arch = "wasm32"))]
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

use crate::host::{Client, Ctx, Frame, Phase, State, Stats};

const SAMPLE_PERIOD: f32 = 0.5;
const MARGIN: f32 = 4.0;
const PADDING: f32 = 4.0;
const BELOW_STATUS: f32 = 18.0;
const TEXT_COLOR: u32 = 0xFFFFFF;
const BACKDROP_ALPHA: u8 = 170;
const MIB: f64 = 1024.0 * 1024.0;
const PHASES_PER_LINE: usize = 4;
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Process {
    ram: u64,
    cpu: f32,
}

#[derive(Default)]
pub struct PerfOverlay {
    #[cfg(not(target_arch = "wasm32"))]
    system: Option<System>,
    #[cfg(not(target_arch = "wasm32"))]
    pid: Option<Pid>,
    process: Process,
    clock: f32,
    lines: Vec<String>,
    width: f32,
}

impl ModuleDef<Client> for PerfOverlay {
    const MANIFEST: Manifest =
        Manifest::new("client_stats").describe("Debug overlay with the client version and performance, toggled with :debug").autoload(10).layer(1000);
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / MIB
}

fn compose(lines: &mut Vec<String>, stats: &Stats, latency: Option<u32>, process: Process) {
    lines.resize_with(9, String::new);
    for line in lines.iter_mut() {
        line.clear();
    }
    let _ = write!(lines[0], "Version {VERSION}");
    let _ = write!(lines[1], "FPS {:.0}", stats.fps);
    let _ = write!(lines[2], "Frame {:.2} ms", stats.frame_ms);
    let _ = match latency {
        Some(ms) => write!(lines[3], "Ping {ms} ms"),
        None => write!(lines[3], "Ping -"),
    };
    let _ = match stats.gpu_ms {
        Some(ms) => write!(lines[4], "GPU {ms:.2} ms ({:.0}%)", (ms / stats.frame_ms.max(0.001) * 100.0).min(100.0)),
        None => write!(lines[4], "GPU -"),
    };
    let _ = match stats.gpu_memory {
        Some(bytes) => write!(lines[5], "VRAM {:.1} MiB  atlas {:.1} MiB / {}", mib(bytes), mib(stats.atlas_bytes), stats.atlas_pages),
        None => write!(lines[5], "Atlas {:.1} MiB / {} pages", mib(stats.atlas_bytes), stats.atlas_pages),
    };
    let _ = write!(lines[6], "RAM {:.1} MiB  CPU {:.0}%", mib(process.ram), process.cpu);
    let _ = write!(lines[7], "Quads {}  draws {}", stats.quads, stats.draw_calls);
    if stats.adapter.is_empty() {
        lines.truncate(8);
    } else {
        lines[8].push_str(&stats.adapter);
    }
    for row in Phase::ALL.chunks(PHASES_PER_LINE) {
        let mut line = String::new();
        for &phase in row {
            let _ = write!(line, "{} {:.1}  ", phase.label(), stats.phases[phase as usize]);
        }
        lines.push(line);
    }
    for &(name, cost) in stats.top_modules.iter().filter(|(name, _)| !name.is_empty()) {
        let mut line = String::new();
        let _ = write!(line, "{name} {cost:.2} ms");
        lines.push(line);
    }
}

impl PerfOverlay {
    fn sample(&mut self) {
        // A browser page has no process of its own to measure, so the overlay
        // shows frame timings only there.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let system = self.system.get_or_insert_with(System::new);
            if self.pid.is_none() {
                self.pid = sysinfo::get_current_pid().ok();
            }
            let Some(pid) = self.pid else { return };
            system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&[pid]),
                false,
                ProcessRefreshKind::nothing().with_memory().with_cpu(),
            );
            if let Some(p) = system.process(pid) {
                self.process = Process { ram: p.memory(), cpu: p.cpu_usage() };
            }
        }
    }

    fn top(state: &State) -> f32 {
        if state.settings.stats { BELOW_STATUS } else { MARGIN }
    }
}

impl Module<Client> for PerfOverlay {
    fn update(&mut self, ctx: &mut Ctx, dt: f32) {
        if !ctx.state.debug {
            self.clock = 0.0;
            return;
        }
        self.clock -= dt;
        if self.clock > 0.0 {
            return;
        }
        self.clock = SAMPLE_PERIOD;
        self.sample();
        let state = &mut *ctx.state;
        compose(&mut self.lines, &state.stats, state.net.latency_ms, self.process);
        let Some(css) = state.boot.as_ref().and_then(|b| b.content.ui.theme.text.get(ui::text::REGULAR)) else { return };
        let style = crate::windows::css_style(css, TEXT_COLOR);
        self.width = self.lines.iter().map(|l| state.text.width(style, l)).fold(0.0, f32::max);
    }

    fn draw(&mut self, ctx: &mut Ctx, frame: &mut Frame) {
        if !ctx.state.debug {
            return;
        }
        let state = &mut *ctx.state;
        let Some(css) = state.boot.as_ref().and_then(|b| b.content.ui.theme.text.get(ui::text::REGULAR)) else { return };
        if self.lines.is_empty() {
            return;
        }
        let style = crate::windows::css_style(css, TEXT_COLOR);
        let line_h = state.text.line_height(style).ceil();
        let (x, y) = (MARGIN, Self::top(state));
        let (w, h) = ((self.width + PADDING * 2.0).ceil(), line_h * self.lines.len() as f32 + PADDING * 2.0);
        let white = state.screen.white;
        frame.overlay.push(Quad::sprite(white, x, y, false).scaled(w, h).tint(0x000000, BACKDROP_ALPHA));
        for (i, line) in self.lines.iter().enumerate() {
            state.text.draw(&mut frame.overlay, style, x + PADDING, y + PADDING + line_h * i as f32, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_show_every_metric_and_reuse_their_buffers() {
        let stats = Stats {
            fps: 60.0,
            frame_ms: 16.0,
            gpu_ms: Some(4.0),
            gpu_memory: Some(64 << 20),
            atlas_bytes: 8 << 20,
            atlas_pages: 2,
            quads: 1200,
            draw_calls: 9,
            adapter: "Test GPU (Vulkan)".into(),
            ..Stats::default()
        };
        let mut lines = Vec::new();
        compose(&mut lines, &stats, Some(42), Process { ram: 300 << 20, cpu: 12.0 });
        assert_eq!(
            lines[..9],
            [
                concat!("Version ", env!("CARGO_PKG_VERSION")),
                "FPS 60",
                "Frame 16.00 ms",
                "Ping 42 ms",
                "GPU 4.00 ms (25%)",
                "VRAM 64.0 MiB  atlas 8.0 MiB / 2",
                "RAM 300.0 MiB  CPU 12%",
                "Quads 1200  draws 9",
                "Test GPU (Vulkan)",
            ]
        );
        let capacity = lines[0].capacity();
        compose(&mut lines, &Stats::default(), None, Process::default());
        assert_eq!(lines[3], "Ping -");
        assert_eq!(lines[4], "GPU -");
        assert_eq!(lines.len(), 10);
        assert_eq!(lines[8], "net 0.0  assets 0.0  update 0.0  draw 0.0  ");
        assert_eq!(lines[0].capacity(), capacity);
    }
}
