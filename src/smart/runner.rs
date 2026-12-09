//! Command execution abstraction, so SMART parsing is testable without
//! hardware and without spawning processes.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Captured result of an external command.
#[derive(Debug, Clone, Default)]
pub struct CommandOutput {
    pub success: bool,
    pub exit_code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Minimal interface needed by the SMART reader.
pub trait CommandRunner {
    fn find(&self, program: &str) -> Option<PathBuf>;
    fn run(&self, program: &Path, args: &[String]) -> Result<CommandOutput, String>;
}

/// Real runner using the system `PATH` and processes.
#[derive(Debug, Clone, Default)]
pub struct SystemRunner;

impl CommandRunner for SystemRunner {
    fn find(&self, program: &str) -> Option<PathBuf> {
        crate::util::which(program)
    }

    fn run(&self, program: &Path, args: &[String]) -> Result<CommandOutput, String> {
        let output = Command::new(program)
            .args(args)
            .output()
            .map_err(|e| format!("failed to run {}: {e}", program.display()))?;
        Ok(CommandOutput {
            success: output.status.success(),
            exit_code: output.status.code(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }
}
