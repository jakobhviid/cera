//! Whether WebKitGTK may draw message bodies on the GPU (ARCHITECTURE.md, "Bodies and the GPU").
//!
//! The CPU is the default, as in Geary and Evolution. `CERA_WEBKIT_GPU=on` opts into the GPU path. A web process
//! crash falls back to the CPU for the rest of the run.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// The variable a person sets to choose the GPU: `on`, or anything else for the CPU.
pub const CHOICE_VAR: &str = "CERA_WEBKIT_GPU";

/// WebKit's own switch, read once when the first web view is made and reported in the log.
pub const WEBKIT_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

const CPU_WHY: &str = "the CPU always, as Geary and Evolution; CERA_WEBKIT_GPU=on for the GPU";

/// What the run does with bodies, and why: said in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub gpu: bool,
    pub why: String,
}

/// Decides from the person's choice and WebKit's own variable, without inspecting the machine.
fn decide(choice: Option<&str>, webkit_var: Option<&str>) -> Decision {
    let gpu = choice == Some("on");
    let why = match webkit_var {
        Some(set) => format!("{WEBKIT_VAR}={set} set before Cera started"),
        None if gpu => format!("{CHOICE_VAR}=on"),
        None => CPU_WHY.to_owned(),
    };
    Decision { gpu, why }
}

/// This run's decision, made once when the first body asks.
static DECISION: LazyLock<Decision> = LazyLock::new(|| {
    let choice = std::env::var(CHOICE_VAR).ok();
    let webkit = std::env::var(WEBKIT_VAR).ok();
    decide(choice.as_deref(), webkit.as_deref())
});

/// Set once a body's web process crashed: the rest of the run draws on the CPU.
static CRASHED: AtomicBool = AtomicBool::new(false);

/// This run's decision, as made.
pub fn decision() -> &'static Decision {
    &DECISION
}

/// Whether a new body view may draw on the GPU: the run's decision, unless a web process crashed since.
pub fn gpu() -> bool {
    DECISION.gpu && !CRASHED.load(Ordering::Relaxed)
}

/// A body's web process crashed: from now on bodies are drawn on the CPU. True the first time, for the log.
pub fn crashed() -> bool {
    !CRASHED.swap(true, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unset_uses_the_cpu() {
        let decision = decide(None, None);
        assert!(!decision.gpu);
        assert_eq!(decision.why, CPU_WHY);
    }

    #[test]
    fn on_uses_the_gpu() {
        let decision = decide(Some("on"), None);
        assert!(decision.gpu);
        assert_eq!(decision.why, "CERA_WEBKIT_GPU=on");
    }

    #[test]
    fn off_uses_the_cpu() {
        let decision = decide(Some("off"), None);
        assert!(!decision.gpu);
        assert_eq!(decision.why, CPU_WHY);
    }

    #[test]
    fn webkits_variable_is_reported() {
        let decision = decide(None, Some("1"));
        assert!(!decision.gpu);
        assert_eq!(decision.why, "WEBKIT_DISABLE_DMABUF_RENDERER=1 set before Cera started");

        let decision = decide(Some("on"), Some("0"));
        assert!(decision.gpu);
        assert_eq!(decision.why, "WEBKIT_DISABLE_DMABUF_RENDERER=0 set before Cera started");
    }
}
