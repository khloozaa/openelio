//! Runs OpenFOAM commands without the user ever opening a terminal.
//! The job runs in its own process group so it can be stopped, paused and resumed as a whole
//! (bash, mpirun and every solver process together).
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// Looks for /usr/lib/openfoam/<version>/etc/bashrc
pub fn find_bashrc() -> Option<PathBuf> {
    for entry in std::fs::read_dir("/usr/lib/openfoam").ok()?.flatten() {
        let p = entry.path().join("etc/bashrc");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Finished,
    Failed,
    Cancelled,
}

/// Shared switches between the window and the thread that runs the job.
#[derive(Default)]
pub struct Control {
    pub cancel: AtomicBool,
    pub paused: AtomicBool,
    /// Process-group id of the running job (0 when nothing runs).
    pid: AtomicU32,
}

impl Control {
    pub fn new() -> Self {
        Self::default()
    }

    /// Prepare for a new job.
    pub fn reset(&self) {
        self.cancel.store(false, Ordering::Relaxed);
        self.paused.store(false, Ordering::Relaxed);
        self.pid.store(0, Ordering::Relaxed);
    }

    fn signal(&self, sig: &str) -> bool {
        let pid = self.pid.load(Ordering::Relaxed);
        if pid == 0 {
            return false;
        }
        // "-- -PID" addresses the whole process group
        Command::new("kill").args(["-s", sig, "--", &format!("-{pid}")]).status().map_or(false, |s| s.success())
    }

    /// Freezes the job (SIGSTOP). It continues exactly where it stopped when resumed.
    pub fn pause(&self) {
        if self.signal("STOP") {
            self.paused.store(true, Ordering::Relaxed);
        }
    }

    pub fn resume(&self) {
        if self.signal("CONT") {
            self.paused.store(false, Ordering::Relaxed);
        }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if self.paused.load(Ordering::Relaxed) {
            // a frozen process only reacts to SIGTERM after it is continued
            self.signal("TERM");
            self.signal("CONT");
            self.paused.store(false, Ordering::Relaxed);
        }
    }
}

/// Runs `cmds` inside the case folder with OpenFOAM loaded, sending each output line to `on_line`.
/// When `ctl.cancel` becomes true the whole process group is stopped.
pub fn run(
    case: &Path,
    bashrc: &Path,
    cmds: &str,
    ctl: &Control,
    mut on_line: impl FnMut(&str),
) -> std::io::Result<Outcome> {
    let script = format!("exec 2>&1; source '{}' && {}", bashrc.display(), cmds);
    let mut child = Command::new("bash")
        .arg("-c")
        .arg(script)
        .current_dir(case)
        .stdout(Stdio::piped())
        .process_group(0) // own process group, so we can stop bash AND the solver together
        .spawn()?;

    ctl.pid.store(child.id(), Ordering::Relaxed);
    let stdout = child.stdout.take().unwrap();
    for line in BufReader::new(stdout).lines() {
        on_line(&line?);
        if ctl.cancel.load(Ordering::Relaxed) {
            ctl.signal("TERM");
            ctl.signal("CONT");
            let _ = child.wait();
            ctl.pid.store(0, Ordering::Relaxed);
            return Ok(Outcome::Cancelled);
        }
    }
    let ok = child.wait()?.success();
    ctl.pid.store(0, Ordering::Relaxed);
    if ctl.cancel.load(Ordering::Relaxed) {
        return Ok(Outcome::Cancelled);
    }
    Ok(if ok { Outcome::Finished } else { Outcome::Failed })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("openelio_runner_{name}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rc = dir.join("bashrc");
        std::fs::write(&rc, "export OPENELIO_TEST=1\n").unwrap();
        (dir, rc)
    }

    #[test]
    fn runs_commands_and_streams_lines() {
        let (dir, rc) = setup("lines");
        let mut lines = Vec::new();
        let out = run(&dir, &rc, "echo one && echo two:$OPENELIO_TEST", &Control::new(), |l| lines.push(l.to_string())).unwrap();
        assert_eq!(out, Outcome::Finished);
        assert_eq!(lines, vec!["one", "two:1"], "the bashrc must be sourced first");
    }

    #[test]
    fn reports_failure_and_merges_error_output() {
        let (dir, rc) = setup("fail");
        let mut lines = Vec::new();
        let out = run(&dir, &rc, "echo oops 1>&2 && false", &Control::new(), |l| lines.push(l.to_string())).unwrap();
        assert_eq!(out, Outcome::Failed);
        assert_eq!(lines, vec!["oops"]);
    }

    #[test]
    fn stops_a_running_job() {
        let (dir, rc) = setup("stop");
        let ctl = Control::new();
        let mut n = 0;
        let start = std::time::Instant::now();
        let out = run(&dir, &rc, "for i in $(seq 1 200); do echo $i; sleep 0.05; done", &ctl, |_| {
            n += 1;
            if n == 3 {
                ctl.stop();
            }
        })
        .unwrap();
        assert_eq!(out, Outcome::Cancelled);
        assert!(n < 20 && start.elapsed().as_secs() < 5, "job must stop quickly, ran {n} lines");
    }

    #[test]
    fn pause_freezes_output_and_resume_continues() {
        let (dir, rc) = setup("pause");
        let ctl = std::sync::Arc::new(Control::new());
        let c2 = ctl.clone();
        let counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let cnt = counter.clone();
        let h = std::thread::spawn(move || {
            run(&dir, &rc, "for i in $(seq 1 40); do echo $i; sleep 0.05; done", &c2, |_| {
                cnt.fetch_add(1, Ordering::Relaxed);
            })
            .unwrap()
        });
        std::thread::sleep(std::time::Duration::from_millis(400));
        ctl.pause();
        assert!(ctl.paused.load(Ordering::Relaxed));
        std::thread::sleep(std::time::Duration::from_millis(150)); // let in-flight output drain
        let frozen = counter.load(Ordering::Relaxed);
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert_eq!(counter.load(Ordering::Relaxed), frozen, "no output while paused");
        ctl.resume();
        std::thread::sleep(std::time::Duration::from_millis(400));
        assert!(counter.load(Ordering::Relaxed) > frozen, "output continues after resume");
        ctl.stop();
        assert_eq!(h.join().unwrap(), Outcome::Cancelled);
    }

    #[test]
    fn signals_do_nothing_without_a_job() {
        let ctl = Control::new();
        ctl.pause();
        assert!(!ctl.paused.load(Ordering::Relaxed));
    }
}
