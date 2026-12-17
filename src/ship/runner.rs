//! Background `ShipPipeline` runner for the single-threaded `Rc` builder UI.
//!
//! `ShipPipeline::run` blocks for minutes during release compilation and
//! requires a `Fn + Send + Sync` progress callback. Events cross back to the UI
//! thread through an `Arc<Mutex<VecDeque<PipelineEvent>>>` drained from a
//! 100 ms `on_interval` hook in `main.rs`, coalescing bursts of compiler output
//! into one reactive update per tick while costing nothing when idle.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use cargo_ship::config::{Platform, ShipConfig};
use cargo_ship::error::ShipError;
use cargo_ship::pipeline::{CancelToken, PackageOutput, PipelineEvent, ShipPipeline, Stage};
use lumina::{Signal, clone};

/// Bounded capacity of the build log ring buffer (in lines).
///
/// A release build of a wgpu application emits thousands of compiler lines;
/// capping the retained tail keeps memory flat across repeated builds.
pub const MAX_LOG_LINES: usize = 2_000;

/// Classification of one line in the build log panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogKind {
    /// Standard output line from cargo or a packaging tool.
    Stdout,
    /// Standard error line (includes cargo's `Compiling ...` progress and errors).
    Stderr,
    /// Stage transition marker (`▶ Compiling`, `✓ Compiling`).
    Stage,
    /// Non-fatal pipeline warning (e.g. shipping without an icon).
    Warning,
    /// Pipeline hook transition line.
    Hook,
}

/// One retained line in the build log ring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    /// Line text (without trailing newline).
    pub text: String,
    /// Visual/semantic line category.
    pub kind: LogKind,
}

/// One produced artifact shown in the Distribute results panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShipArtifact {
    /// Absolute path to the built artifact on disk.
    pub path: PathBuf,
    /// Format label (e.g. `"App"`, `"Dmg"`, `"Deb"`, `"web"`).
    pub format: String,
    /// File or directory size in bytes.
    pub size_bytes: u64,
}

impl From<PackageOutput> for ShipArtifact {
    fn from(out: PackageOutput) -> Self {
        Self {
            path: out.path,
            format: out.format,
            size_bytes: out.size_bytes,
        }
    }
}

/// Lifecycle state of the workspace's build runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BuildState {
    /// No build has run yet (or state was reset).
    Idle,
    /// A pipeline is executing on the worker thread.
    Running {
        platform: Platform,
        stage: Stage,
        started: Instant,
        status_line: String,
    },
    /// Cancellation was requested; waiting for the worker thread to stop the child process.
    Cancelling {
        platform: Platform,
        stage: Stage,
        started: Instant,
    },
    /// Pipeline finished and produced distributable artifacts.
    Done {
        platform: Platform,
        outputs: Vec<ShipArtifact>,
        elapsed: Duration,
    },
    /// Pipeline failed with an error during `stage`.
    Failed {
        platform: Platform,
        error: String,
        stage: Stage,
        elapsed: Duration,
    },
    /// User cancelled the build cleanly.
    Cancelled {
        platform: Platform,
        elapsed: Duration,
    },
}

type PipelineResultSlot = Arc<Mutex<Option<Result<Vec<PackageOutput>, ShipError>>>>;

struct ActiveRun {
    platform: Platform,
    started: Instant,
    cancel: CancelToken,
    events: Arc<Mutex<VecDeque<PipelineEvent>>>,
    result: PipelineResultSlot,
}

struct RunnerInner {
    log: VecDeque<LogLine>,
    first_error_line: Option<usize>,
    active: Option<ActiveRun>,
}

/// Workspace-owned build runner that survives switching between Screens,
/// Materials, and Distribute views.
#[derive(Clone)]
pub struct BuildRunner {
    /// Reactive build lifecycle state.
    pub state: Signal<BuildState>,
    /// Monotonically incremented whenever new lines arrive in the log ring.
    pub log_revision: Signal<u64>,
    inner: Rc<RefCell<RunnerInner>>,
}

impl BuildRunner {
    /// Create a new idle build runner.
    pub fn new() -> Self {
        Self {
            state: Signal::new(BuildState::Idle),
            log_revision: Signal::new(0),
            inner: Rc::new(RefCell::new(RunnerInner {
                log: VecDeque::new(),
                first_error_line: None,
                active: None,
            })),
        }
    }

    /// Returns `true` while a build is running or cancelling.
    pub fn is_active(&self) -> bool {
        matches!(
            self.state.get_untracked(),
            BuildState::Running { .. } | BuildState::Cancelling { .. }
        )
    }

    /// Launch `ShipPipeline` on a background thread for `platform`.
    ///
    /// Returns `Err` if a build is already running.
    pub fn start(
        &self,
        config: ShipConfig,
        project_dir: PathBuf,
        platform: Platform,
    ) -> Result<(), &'static str> {
        if self.is_active() {
            return Err("A build is already running");
        }

        let events: Arc<Mutex<VecDeque<PipelineEvent>>> = Arc::new(Mutex::new(VecDeque::new()));
        let result: PipelineResultSlot = Arc::new(Mutex::new(None));
        let cancel = CancelToken::new();
        let started = Instant::now();

        {
            let mut inner = self.inner.borrow_mut();
            inner.log.clear();
            inner.first_error_line = None;
            inner.active = Some(ActiveRun {
                platform,
                started,
                cancel: cancel.clone(),
                events: Arc::clone(&events),
                result: Arc::clone(&result),
            });
        }

        self.state.set(BuildState::Running {
            platform,
            stage: Stage::Compile,
            started,
            status_line: "Starting pipeline\u{2026}".into(),
        });
        self.log_revision.update(|r| *r += 1);

        thread::spawn(clone!(
            [events => events_cb, result => result_slot],
            move || {
                let outcome = ShipPipeline::new(config)
                    .project_dir(project_dir)
                    .cancel_token(cancel)
                    .on_progress(move |ev| {
                        if let Ok(mut q) = events_cb.lock() {
                            q.push_back(ev);
                        }
                    })
                    .run(platform);
                if let Ok(mut slot) = result_slot.lock() {
                    *slot = Some(outcome);
                }
            }
        ));

        Ok(())
    }

    /// Request cooperative cancellation of the active build.
    pub fn cancel(&self) {
        let cancel_info = {
            let inner = self.inner.borrow();
            inner
                .active
                .as_ref()
                .map(|a| (a.cancel.clone(), a.platform, a.started))
        };
        if let Some((token, platform, started)) = cancel_info {
            token.cancel();
            let stage = match self.state.get_untracked() {
                BuildState::Running { stage, .. } | BuildState::Cancelling { stage, .. } => stage,
                _ => Stage::Compile,
            };
            self.state.set(BuildState::Cancelling {
                platform,
                stage,
                started,
            });
        }
    }

    /// Drain queued pipeline events from the worker thread and finalize state
    /// when the worker finishes. Called on a 100 ms interval; no-ops when idle.
    pub fn drain(&self) {
        let (pending_events, finished) = {
            let inner = self.inner.borrow();
            let Some(active) = inner.active.as_ref() else {
                return;
            };
            let mut drained = Vec::new();
            if let Ok(mut q) = active.events.lock() {
                drained.extend(q.drain(..));
            }
            let done = active
                .result
                .lock()
                .ok()
                .and_then(|mut slot| slot.take())
                .map(|res| (res, active.platform, active.started));
            (drained, done)
        };

        let mut log_changed = false;
        for event in pending_events {
            self.apply_event(event);
            log_changed = true;
        }

        if let Some((outcome, platform, started)) = finished {
            let elapsed = started.elapsed();
            let last_stage = match self.state.get_untracked() {
                BuildState::Running { stage, .. } | BuildState::Cancelling { stage, .. } => stage,
                _ => Stage::Compile,
            };
            self.inner.borrow_mut().active = None;
            match outcome {
                Ok(outputs) => {
                    self.state.set(BuildState::Done {
                        platform,
                        outputs: outputs.into_iter().map(ShipArtifact::from).collect(),
                        elapsed,
                    });
                }
                Err(ShipError::Cancelled) => {
                    self.push_log_line(LogLine {
                        text: "Build cancelled by user.".into(),
                        kind: LogKind::Warning,
                    });
                    log_changed = true;
                    self.state.set(BuildState::Cancelled { platform, elapsed });
                }
                Err(err) => {
                    let msg = err.to_string();
                    // Only append the error to the log if live stderr did not
                    // already stream an `error:` line (avoids repeating cargo's
                    // stderr tail twice below the red error banner).
                    if self.first_error_line().is_none() {
                        self.push_log_line(LogLine {
                            text: format!("error: {msg}"),
                            kind: LogKind::Stderr,
                        });
                        log_changed = true;
                    }
                    self.state.set(BuildState::Failed {
                        platform,
                        error: msg,
                        stage: last_stage,
                        elapsed,
                    });
                }
            }
        }

        if log_changed {
            self.log_revision.update(|r| *r += 1);
        }
    }

    /// Apply one [`PipelineEvent`] to the log ring and live status state.
    ///
    /// Separated from threading so the runner state machine is unit-testable
    /// with scripted event sequences and no cargo invocation.
    pub fn apply_event(&self, event: PipelineEvent) {
        match event {
            PipelineEvent::StageStarted { stage, message } => {
                self.push_log_line(LogLine {
                    text: format!("\u{25B6} {stage} \u{2014} {message}"),
                    kind: LogKind::Stage,
                });
                let current = self.state.get_untracked();
                match current {
                    BuildState::Running {
                        platform, started, ..
                    } => {
                        self.state.set(BuildState::Running {
                            platform,
                            stage,
                            started,
                            status_line: message,
                        });
                    }
                    BuildState::Cancelling {
                        platform, started, ..
                    } => {
                        self.state.set(BuildState::Cancelling {
                            platform,
                            stage,
                            started,
                        });
                    }
                    _ => {}
                }
            }
            PipelineEvent::StageCompleted { stage } => {
                self.push_log_line(LogLine {
                    text: format!("\u{2713} {stage}"),
                    kind: LogKind::Stage,
                });
            }
            PipelineEvent::HookStarted { command, .. } => {
                self.push_log_line(LogLine {
                    text: format!("hook: {command}"),
                    kind: LogKind::Hook,
                });
            }
            PipelineEvent::HookCompleted {
                command, exit_code, ..
            } => {
                self.push_log_line(LogLine {
                    text: format!("hook: {command} (exit {exit_code})"),
                    kind: LogKind::Hook,
                });
            }
            PipelineEvent::Output { line, is_stderr } => {
                let kind = if is_stderr {
                    LogKind::Stderr
                } else {
                    LogKind::Stdout
                };
                if let Some(status) = extract_progress_status(&line)
                    && let BuildState::Running {
                        platform,
                        stage,
                        started,
                        ..
                    } = self.state.get_untracked()
                {
                    self.state.set(BuildState::Running {
                        platform,
                        stage,
                        started,
                        status_line: status,
                    });
                }
                self.push_log_line(LogLine { text: line, kind });
            }
            PipelineEvent::Warning { message } => {
                self.push_log_line(LogLine {
                    text: format!("\u{26A0} {message}"),
                    kind: LogKind::Warning,
                });
            }
            _ => {}
        }
    }

    fn push_log_line(&self, line: LogLine) {
        let mut inner = self.inner.borrow_mut();
        if inner.log.len() >= MAX_LOG_LINES {
            inner.log.pop_front();
            inner.first_error_line = inner.first_error_line.and_then(|idx| idx.checked_sub(1));
        }
        let is_error = line.kind == LogKind::Stderr && is_compiler_error_line(&line.text);
        if is_error && inner.first_error_line.is_none() {
            inner.first_error_line = Some(inner.log.len());
        }
        inner.log.push_back(line);
    }

    /// Copy of the currently retained log lines (bounded by [`MAX_LOG_LINES`]).
    pub fn log_snapshot(&self) -> Vec<LogLine> {
        self.inner.borrow().log.iter().cloned().collect()
    }

    /// Plain-text join of all retained log lines (for Copy Log).
    pub fn log_as_text(&self) -> String {
        let inner = self.inner.borrow();
        let mut out = String::new();
        for (i, line) in inner.log.iter().enumerate() {
            if i > 0 {
                out.push('\n');
            }
            out.push_str(&line.text);
        }
        out
    }

    /// Index of the first detected error line in [`log_snapshot`], if any.
    pub fn first_error_line(&self) -> Option<usize> {
        self.inner.borrow().first_error_line
    }

    /// Reset idle/completed state when switching projects (never interrupts an
    /// active build).
    pub fn reset_if_idle(&self) {
        if self.is_active() {
            return;
        }
        {
            let mut inner = self.inner.borrow_mut();
            inner.log.clear();
            inner.first_error_line = None;
        }
        self.state.set(BuildState::Idle);
        self.log_revision.update(|r| *r += 1);
    }
}

impl Default for BuildRunner {
    fn default() -> Self {
        Self::new()
    }
}

/// Extract a clean one-line status summary from cargo's stderr lines
/// (`Compiling foo v1.2.3`, `Finished ...`, `Packaging ...`).
fn extract_progress_status(line: &str) -> Option<String> {
    let trimmed = line.trim();
    for prefix in [
        "Compiling ",
        "Checking ",
        "Updating ",
        "Downloading ",
        "Finished ",
        "Creating ",
        "Bundling ",
    ] {
        if trimmed.starts_with(prefix) {
            return Some(trimmed.to_string());
        }
    }
    None
}

fn is_compiler_error_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("error:") || trimmed.starts_with("error[E")
}

/// Format a byte count into a human-readable file size (`1.4 MB`, `420 KB`).
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Format an elapsed duration concisely (`12s`, `2m 04s`).
pub fn format_elapsed(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    if secs < 60 {
        format!("{secs}s")
    } else {
        format!("{}m {:02}s", secs / 60, secs % 60)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn scripted_events_advance_stage_status_and_error_tracking() {
        let runner = BuildRunner::new();
        runner.state.set(BuildState::Running {
            platform: Platform::Linux,
            stage: Stage::Compile,
            started: Instant::now(),
            status_line: String::new(),
        });

        runner.apply_event(PipelineEvent::StageStarted {
            stage: Stage::Compile,
            message: "Compiling with cargo build".into(),
        });
        runner.apply_event(PipelineEvent::Output {
            line: "   Compiling lumina-ui v0.1.0".into(),
            is_stderr: true,
        });
        runner.apply_event(PipelineEvent::Warning {
            message: "No icon source configured".into(),
        });
        runner.apply_event(PipelineEvent::Output {
            line: "error[E0425]: cannot find value `x`".into(),
            is_stderr: true,
        });
        runner.apply_event(PipelineEvent::StageStarted {
            stage: Stage::Bundle,
            message: "Bundling for linux".into(),
        });

        match runner.state.get_untracked() {
            BuildState::Running {
                stage, status_line, ..
            } => {
                assert_eq!(stage, Stage::Bundle);
                assert_eq!(status_line, "Bundling for linux");
            }
            other => panic!("expected Running, got {other:?}"),
        }

        let log = runner.log_snapshot();
        assert_eq!(log.len(), 5);
        assert_eq!(log[0].kind, LogKind::Stage);
        assert_eq!(log[1].kind, LogKind::Stderr);
        assert_eq!(log[2].kind, LogKind::Warning);
        assert_eq!(runner.first_error_line(), Some(3));
    }

    #[test]
    fn log_ring_bounds_at_max_log_lines_and_shifts_first_error() {
        let runner = BuildRunner::new();
        runner.apply_event(PipelineEvent::Output {
            line: "error: first failure".into(),
            is_stderr: true,
        });
        assert_eq!(runner.first_error_line(), Some(0));

        for i in 0..MAX_LOG_LINES {
            runner.apply_event(PipelineEvent::Output {
                line: format!("line {i}"),
                is_stderr: false,
            });
        }

        let log = runner.log_snapshot();
        assert_eq!(log.len(), MAX_LOG_LINES);
        assert_eq!(log.first().unwrap().text, "line 0");
        assert_eq!(
            log.last().unwrap().text,
            format!("line {}", MAX_LOG_LINES - 1)
        );
        assert_eq!(runner.first_error_line(), None);
    }

    #[test]
    fn format_helpers_produce_readable_strings() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(3 * 1024 * 1024), "3.0 MB");
        assert_eq!(format_elapsed(Duration::from_secs(9)), "9s");
        assert_eq!(format_elapsed(Duration::from_secs(125)), "2m 05s");
    }
}
