use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use homedeck_core::CancellationToken;

use crate::process::{CommandSpec, Launcher, Outcome};

pub(crate) const RESULT_JSON: &str = r#"{
  "crispasr": {"backend": "gigaam", "model": "m", "language": "ru"},
  "transcription": [
    {"offsets": {"from": 0, "to": 2000}, "speaker": "(speaker 0) ", "text": " Привет. "},
    {"offsets": {"from": 2500, "to": 4000}, "speaker": "(speaker 1) ", "text": "Как дела?"}
  ]
}"#;

pub(crate) const ENGINE_LINES: [&str; 5] = [
    "crispasr: audio: 160000 samples (10.0 s) @ 16000 Hz, 8 threads",
    "whisper_vad_segments_from_probs: VAD segment 0: start = 0.00, end = 4.00",
    "crispasr[diarize]: foxnose global pass",
    "crispasr: progress = 50%",
    "[00:00:00.000 --> 00:00:02.000]  (speaker 0) Привет.",
];

/// Whether this platform's built-in catalog ships one executable for both builds (macOS
/// on Apple silicon), so a CPU build exists wherever the GPU build does.
pub(crate) fn cpu_shares_gpu_executable() -> bool {
    let catalog = crate::catalog::built_in();
    let (Some(source), Some((os, arch))) =
        (catalog.engine.as_ref(), crate::catalog::current_platform())
    else {
        return false;
    };
    let assets = crate::catalog::assets_for(source, os, arch);
    let of = |build| assets.iter().find(|asset| asset.build == build);
    matches!(
        (of(crate::model::EngineBuild::Cpu), of(crate::model::EngineBuild::Gpu)),
        (Some(cpu), Some(gpu)) if cpu.asset == gpu.asset
    )
}

/// How long an engine waits for the others before a test is left to fail.
const TOGETHER_PATIENCE: Duration = Duration::from_secs(30);

/// Stands in for every program the module starts: it answers ffprobe from a table, writes
/// the WAV, the engine's result and the PDF, replays scripted engine output, and counts
/// how many engines run at once.
pub(crate) struct FakeLauncher {
    pub(crate) probes: HashMap<String, (f64, u32)>,
    pub(crate) default_probe: Option<(f64, u32)>,
    pub(crate) backends: Vec<String>,
    pub(crate) version: String,
    pub(crate) engine_lines: Vec<String>,
    pub(crate) result_json: String,
    pub(crate) gpu_exit: i32,
    pub(crate) cpu_exit: i32,
    pub(crate) ffmpeg_exit: i32,
    pub(crate) browser_exit: i32,
    pub(crate) engine_hold: Duration,
    /// An engine ends only after this many have been running at once, so that a test of
    /// parallel runs does not depend on how fast the machine starts threads.
    pub(crate) engines_together: usize,
    pub(crate) running: AtomicUsize,
    pub(crate) max_running: AtomicUsize,
    pub(crate) commands: Mutex<Vec<String>>,
    pub(crate) engine_runs: Mutex<Vec<(bool, String)>>,
}

impl Default for FakeLauncher {
    fn default() -> Self {
        Self {
            probes: HashMap::new(),
            default_probe: None,
            backends: ["gigaam", "cohere_v2", "whisper"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            version: "0.8.58".to_string(),
            engine_lines: ENGINE_LINES.iter().map(|line| line.to_string()).collect(),
            result_json: RESULT_JSON.to_string(),
            gpu_exit: 0,
            cpu_exit: 0,
            ffmpeg_exit: 0,
            browser_exit: 0,
            engine_hold: Duration::ZERO,
            engines_together: 1,
            running: AtomicUsize::new(0),
            max_running: AtomicUsize::new(0),
            commands: Mutex::new(Vec::new()),
            engine_runs: Mutex::new(Vec::new()),
        }
    }
}

impl FakeLauncher {
    pub(crate) fn with_probe(mut self, name: &str, duration: f64, tracks: u32) -> Self {
        self.probes.insert(name.to_string(), (duration, tracks));
        self
    }

    pub(crate) fn with_default_probe(mut self, duration: f64, tracks: u32) -> Self {
        self.default_probe = Some((duration, tracks));
        self
    }

    pub(crate) fn commands_of(&self, program: &str) -> Vec<String> {
        self.commands
            .lock()
            .unwrap()
            .iter()
            .filter(|command| command.starts_with(program))
            .cloned()
            .collect()
    }

    fn engine(
        &self,
        spec: &CommandSpec,
        cancel: &CancellationToken,
        on_start: &mut dyn FnMut(u32),
        on_line: &mut dyn FnMut(&str),
    ) -> Outcome {
        // Where the catalog ships one executable for both builds (macOS on Apple silicon)
        // the CPU build is that executable told `--gpu-backend cpu`.
        let gpu = spec.program.to_string_lossy().contains("vulkan")
            && value_after(&spec.args, "--gpu-backend") != Some("cpu");
        on_start(if gpu { 9001 } else { 9002 });
        let now = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_running.fetch_max(now, Ordering::SeqCst);
        let language = value_after(&spec.args, "-l").unwrap_or_default();
        self.engine_runs
            .lock()
            .unwrap()
            .push((gpu, language.to_string()));

        for line in &self.engine_lines {
            on_line(line);
        }
        let started = Instant::now();
        let mut cancelled = false;
        let alone = || {
            self.max_running.load(Ordering::SeqCst) < self.engines_together
                && started.elapsed() < TOGETHER_PATIENCE
        };
        while started.elapsed() < self.engine_hold || alone() {
            if cancel.is_cancelled() {
                cancelled = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let code = if gpu { self.gpu_exit } else { self.cpu_exit };
        if !cancelled
            && code == 0
            && let Some(base) = value_after(&spec.args, "-of")
        {
            std::fs::write(format!("{base}.json"), &self.result_json).unwrap();
        }
        self.running.fetch_sub(1, Ordering::SeqCst);
        Outcome {
            code: Some(code),
            cancelled,
            timed_out: false,
        }
    }
}

fn value_after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let index = args.iter().position(|arg| arg == flag)?;
    args.get(index + 1).map(String::as_str)
}

impl Launcher for FakeLauncher {
    fn run(
        &self,
        spec: &CommandSpec,
        cancel: &CancellationToken,
        on_start: &mut dyn FnMut(u32),
        on_line: &mut dyn FnMut(&str),
    ) -> std::io::Result<Outcome> {
        self.commands.lock().unwrap().push(spec.display());
        let stem = spec
            .program
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let exit = |code: i32| {
            Ok(Outcome {
                code: Some(code),
                ..Outcome::default()
            })
        };
        match stem.as_str() {
            "ffprobe" => {
                let name = spec
                    .args
                    .last()
                    .and_then(|path| Path::new(path).file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let Some((duration, tracks)) =
                    self.probes.get(&name).copied().or(self.default_probe)
                else {
                    return exit(1);
                };
                let streams: Vec<String> = (0..tracks)
                    .map(|index| format!("{{\"index\": {index}}}"))
                    .collect();
                on_line(&format!(
                    "{{\"streams\": [{}], \"format\": {{\"duration\": \"{duration}\"}}}}",
                    streams.join(",")
                ));
                exit(0)
            }
            "ffmpeg" => {
                on_start(8001);
                if self.ffmpeg_exit != 0 {
                    on_line("Stream map '0:a:0' matches no streams.");
                    return exit(self.ffmpeg_exit);
                }
                if let Some(target) = spec.args.last().filter(|arg| arg.ends_with(".wav")) {
                    std::fs::write(target, b"RIFF").unwrap();
                }
                exit(0)
            }
            name if name.starts_with("crispasr") => {
                if spec.args.iter().any(|arg| arg == "--version") {
                    on_line(&format!("crispasr {} (git abc, Release)", self.version));
                    on_line(&format!("version       : {}", self.version));
                    return exit(0);
                }
                if spec.args.iter().any(|arg| arg == "--list-backends-json") {
                    let backends: Vec<String> = self
                        .backends
                        .iter()
                        .map(|name| format!("{{\"name\":\"{name}\"}}"))
                        .collect();
                    on_line(&format!("{{\"backends\":[{}]}}", backends.join(",")));
                    return exit(0);
                }
                Ok(self.engine(spec, cancel, on_start, on_line))
            }
            _ => {
                on_start(7001);
                if self.browser_exit != 0 {
                    return exit(self.browser_exit);
                }
                for arg in &spec.args {
                    if let Some(target) = arg.strip_prefix("--print-to-pdf=") {
                        std::fs::write(target, b"%PDF-1.4").unwrap();
                    }
                }
                exit(0)
            }
        }
    }
}

/// Answers every command the same way, whatever it is: scripted lines and an outcome, or
/// an error instead of starting.
pub(crate) struct ScriptedLauncher {
    pub(crate) lines: Vec<String>,
    pub(crate) outcome: Outcome,
    pub(crate) start_error: bool,
    pub(crate) commands: Mutex<Vec<String>>,
}

impl ScriptedLauncher {
    pub(crate) fn new(lines: &[&str], outcome: Outcome) -> Self {
        Self {
            lines: lines.iter().map(|line| line.to_string()).collect(),
            outcome,
            start_error: false,
            commands: Mutex::new(Vec::new()),
        }
    }

    pub(crate) fn failing_to_start() -> Self {
        Self {
            start_error: true,
            ..Self::new(&[], Outcome::default())
        }
    }
}

impl Launcher for ScriptedLauncher {
    fn run(
        &self,
        spec: &CommandSpec,
        _cancel: &CancellationToken,
        on_start: &mut dyn FnMut(u32),
        on_line: &mut dyn FnMut(&str),
    ) -> std::io::Result<Outcome> {
        self.commands.lock().unwrap().push(spec.display());
        if self.start_error {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        }
        on_start(4242);
        for line in &self.lines {
            on_line(line);
        }
        Ok(self.outcome)
    }
}
