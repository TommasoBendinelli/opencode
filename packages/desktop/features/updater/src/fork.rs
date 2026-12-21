//! Mac builds of this fork use the same Rune service, menu, user preferences
//! and quit handshake, but only consume our own successful nightly workflow.
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;

use rune_update::machine::Target;
use rune_update::platform::{Platform, Report, StageStep};

#[derive(Clone)]
struct Candidate {
    version: String,
    digest: String,
    receipt: String,
}

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Offered(Candidate),
    Prepared(Candidate),
}

pub(crate) struct Nightly {
    helper: PathBuf,
    state: Mutex<State>,
}

impl Nightly {
    pub(crate) fn new() -> Option<Self> {
        let exe = std::env::current_exe().ok()?;
        // A copied app, a fixture or a development binary may never change the installed app.
        if exe != std::path::Path::new("/Applications/OpenCode.app/Contents/MacOS/OpenCode") {
            return None;
        }
        Some(Self {
            helper: exe.parent()?.parent()?.join("Resources/fork/nightly.sh"),
            state: Mutex::default(),
        })
    }

    fn run(&self, action: &str, receipt: &str) -> Result<String, String> {
        let home = std::env::home_dir().ok_or("Missing home directory")?;
        let output = Command::new("/bin/bash")
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .current_dir(home)
            .arg(&self.helper)
            .args([action, receipt])
            .output()
            .map_err(|e| format!("Could not start the fork updater: {e}"))?;
        if !output.status.success() {
            let err = String::from_utf8_lossy(&output.stderr);
            opencode_kernel::diag_eprintln!("fork updater {action}: {err}");
            return Err(match action {
                "check" => "Could not check your OpenCode fork. Check GitHub CLI access and the nightly build.",
                "prepare" => "Could not download or verify the fork update. Check GitHub CLI access and local code signing.",
                _ => "Could not install the update. Check App Management permissions for OpenCode.",
            }.to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Platform for Nightly {
    fn version(&self) -> &str {
        crate::build_version()
    }

    fn check(&self) -> Result<Option<Target>, String> {
        let receipt = self.run("check", "")?;
        if receipt.is_empty() {
            *self.state() = State::Idle;
            return Ok(None);
        }
        let fields: Vec<_> = receipt.split_ascii_whitespace().collect();
        let [version, _, _, _, _, digest] = fields.as_slice() else {
            return Err("Invalid fork build metadata".to_owned());
        };
        let version = (*version).to_owned();
        *self.state() = State::Offered(Candidate {
            version: version.clone(),
            digest: (*digest).to_owned(),
            receipt,
        });
        Ok(Some(Target::Restart(version)))
    }

    fn stage(&self, report: Report<'_>) -> Result<(), String> {
        let candidate = match &*self.state() {
            State::Offered(c) => c.clone(),
            _ => return Err("No fork build selected".to_owned()),
        };
        report(StageStep::Downloading { delta: false }, 0, 0);
        self.run("prepare", &candidate.receipt)?;
        report(StageStep::Verifying, 1, 1);
        *self.state() = State::Prepared(candidate);
        Ok(())
    }

    fn pending_version_digest(&self) -> Option<(String, Option<String>)> {
        match &*self.state() {
            State::Offered(c) | State::Prepared(c) => {
                Some((c.version.clone(), Some(c.digest.clone())))
            }
            State::Idle => None,
        }
    }

    fn has_staged(&self) -> bool {
        matches!(*self.state(), State::Prepared(_))
    }

    fn staged_digest(&self) -> Option<String> {
        match &*self.state() {
            State::Prepared(c) => Some(c.digest.clone()),
            _ => None,
        }
    }

    fn stage_allows_external_fallback(&self) -> bool {
        false
    }

    fn supports_install_on_quit(&self) -> bool {
        true
    }

    fn relaunches(&self) -> bool {
        // Rune relaunches after an explicit Restart. Normal quit stays quit.
        true
    }

    fn install(&self) -> Result<(), String> {
        let receipt = match &*self.state() {
            State::Prepared(c) => c.receipt.clone(),
            _ => return Err("No verified fork build is ready".to_owned()),
        };
        self.run("apply", &receipt)?;
        *self.state() = State::Idle;
        Ok(())
    }

    fn install_on_quit(&self) {
        if let Err(why) = self.install() {
            opencode_kernel::diag_eprintln!("fork updater: {why}");
        }
    }
}
