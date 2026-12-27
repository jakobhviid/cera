//! Whether WebKitGTK may draw message bodies on the GPU (ARCHITECTURE.md, "Linux", "Message bodies and the GPU").
//!
//! WebKitGTK 2.42 and later draw a page on the GPU in its web process and hand it to the window as DMA-BUF buffers.
//! Where the GPU cannot make them the web process fails quietly and the body is painted blank: NVIDIA's proprietary
//! driver (Debian and Gentoo patch WebKit to turn the path off there; WebKit itself would not, bug 262607), virtual
//! machines whose GPU has no 3D (virtio-gpu without virgl: Mesa's "failed to create dri2 screen"), remote desktops,
//! machines with Mesa's software driver only. A view whose `hardware-acceleration-policy` is `NEVER` draws on the CPU
//! and shares its pixels through memory, which works everywhere; Geary and Evolution set it on every view.
//!
//! Cera keeps the GPU where it works, and asks once a run, as the app starts, what WebKit's web process will ask: open
//! the render node, make a GBM device on it, start EGL on it, and read which driver answered. It asks in a child
//! process ([`probe_main`], `cera --probe-gpu`), so a driver that crashes or hangs takes the child, never the app,
//! and that answer is "not usable". Where the answer is not a hardware driver, or is NVIDIA's, bodies are drawn on the
//! CPU for the run; and where a body's web process crashes anyway, the rest of the run draws on the CPU ([`crashed`]).
//! `CERA_WEBKIT_GPU=on` keeps the GPU whatever the probe says, `off` draws on the CPU without asking; WebKit's own
//! `WEBKIT_DISABLE_DMABUF_RENDERER`, when the person set it, is left to WebKit and reported.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The hidden argument that makes `cera` the probe's child.
pub const PROBE_ARG: &str = "--probe-gpu";

/// The variable a person sets to choose: `on`, `off`, or `auto` (the same as unset).
pub const CHOICE_VAR: &str = "CERA_WEBKIT_GPU";

/// WebKit's own switch, read once when the first web view is made: anything but `0` draws on the CPU.
pub const WEBKIT_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// How long the child may take; a driver stuck longer is taken as one that does not work.
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// What the run does with bodies, and why: said in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub gpu: bool,
    pub why: String,
}

/// What the probe found on the render node WebKit will use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Probe {
    /// No render node at all: WebKit itself then shares pages through memory, which works.
    NoDevice,
    /// The device answered: its node, EGL's vendor and Mesa's driver name (when Mesa says it).
    Answered { node: String, vendor: String, driver: Option<String> },
    /// A step failed: which, on which node.
    Failed(String),
}

/// Decides, from the person's choice and what the probe found; `probe` is called only when the choice leaves it to
/// Cera.
pub fn decide(choice: Option<&str>, webkit_var: Option<&str>, probe: impl FnOnce() -> Probe) -> Decision {
    let decision = |gpu: bool, why: String| Decision { gpu, why };
    if let Some(set) = webkit_var {
        // WebKit reads anything but "0" as off, an empty value too.
        let gpu = set == "0";
        return decision(gpu, format!("{WEBKIT_VAR}={set} set before Cera started"));
    }
    match choice.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("on" | "1" | "yes" | "true") => return decision(true, format!("{CHOICE_VAR}=on")),
        Some("off" | "0" | "no" | "false") => return decision(false, format!("{CHOICE_VAR}=off")),
        _ => {}
    }
    match probe() {
        Probe::NoDevice => decision(true, "no GPU render node: WebKit shares pages through memory itself".into()),
        Probe::Failed(why) => decision(false, format!("the GPU cannot make WebKit's buffers: {why}")),
        Probe::Answered { node, vendor, driver } => {
            let named = driver.as_deref().unwrap_or("unnamed");
            if vendor.contains("NVIDIA") {
                decision(false, format!("{node} is NVIDIA's proprietary driver, whose buffers WebKit paints blank"))
            } else if driver.as_deref().is_some_and(is_software) {
                decision(false, format!("{node} has Mesa's software driver only ({named})"))
            } else {
                decision(true, format!("{node} answered with {vendor}'s {named} driver"))
            }
        }
    }
}

/// Mesa's drivers that draw on the CPU: WebKit's GPU path through them is slower than drawing on the CPU directly,
/// where it works at all.
fn is_software(driver: &str) -> bool {
    matches!(driver, "swrast" | "kms_swrast" | "llvmpipe" | "softpipe" | "lavapipe")
}

/// This run's decision, made by the first to ask: [`start`] asks as the app starts, so the first body rarely waits.
static DECISION: LazyLock<Decision> = LazyLock::new(|| {
    let choice = std::env::var(CHOICE_VAR).ok();
    let webkit = std::env::var(WEBKIT_VAR).ok();
    decide(choice.as_deref(), webkit.as_deref(), probe_in_child)
});

/// Set once a body's web process crashed: the rest of the run draws on the CPU.
static CRASHED: AtomicBool = AtomicBool::new(false);

/// Starts deciding on a thread of its own, as the app starts; [`gpu`] waits for it, if it has not finished.
pub fn start() {
    let _ = std::thread::Builder::new().name("webkit-gpu".into()).spawn(|| LazyLock::force(&DECISION));
}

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

/// Runs `cera --probe-gpu` and reads its one line; a crash, a hang or an unreadable answer is a failure.
fn probe_in_child() -> Probe {
    let Ok(program) = std::env::current_exe() else { return Probe::Failed("Cera's own program was not found".into()) };
    let child = Command::new(program).arg(PROBE_ARG).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    let Ok(mut child) = child else { return Probe::Failed("the probe did not start".into()) };
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < PROBE_TIMEOUT => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let mut answer = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut answer);
    }
    match status {
        None => Probe::Failed(format!("the driver did not answer in {} s", PROBE_TIMEOUT.as_secs())),
        Some(status) if !status.success() => Probe::Failed(format!("the probe stopped ({status})")),
        Some(_) => parse(answer.trim()).unwrap_or_else(|| Probe::Failed(format!("the probe said {answer:?}"))),
    }
}

/// The child's line: `none`, `failed <why>` or `answered <node>\t<vendor>\t<driver>` (the driver empty when unnamed).
fn parse(line: &str) -> Option<Probe> {
    if line == "none" {
        return Some(Probe::NoDevice);
    }
    if let Some(why) = line.strip_prefix("failed ") {
        return Some(Probe::Failed(why.to_owned()));
    }
    let mut parts = line.strip_prefix("answered ")?.split('\t');
    let (node, vendor, driver) = (parts.next()?, parts.next()?, parts.next()?);
    Some(Probe::Answered {
        node: node.to_owned(),
        vendor: vendor.to_owned(),
        driver: (!driver.is_empty()).then(|| driver.to_owned()),
    })
}

/// The child: asks the GPU and prints one line ([`parse`]'s), then exits.
pub fn probe_main() {
    let line = match probe() {
        Probe::NoDevice => "none".to_owned(),
        Probe::Failed(why) => format!("failed {why}"),
        Probe::Answered { node, vendor, driver } => {
            format!("answered {node}\t{}\t{}", vendor.replace('\t', " "), driver.unwrap_or_default())
        }
    };
    println!("{line}");
}

/// The render node WebKit will use: `WEBKIT_WEB_RENDER_DEVICE_FILE` when set, as WebKit reads it; else the boot GPU's
/// (GNOME's compositor draws on it, and WebKit follows the compositor's display), else the first.
fn render_node() -> Option<PathBuf> {
    if let Some(set) = std::env::var_os("WEBKIT_WEB_RENDER_DEVICE_FILE").filter(|set| !set.is_empty()) {
        return Some(PathBuf::from(set));
    }
    let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev/dri")
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("renderD")))
        .collect();
    nodes.sort();
    let boot = |node: &Path| -> bool {
        let name = node.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        std::fs::read_to_string(format!("/sys/class/drm/{name}/device/boot_vga")).is_ok_and(|flag| flag.trim() == "1")
    };
    nodes.iter().find(|node| boot(node)).or(nodes.first()).cloned()
}

const EGL_PLATFORM_GBM_KHR: c_int = 0x31D7;
const EGL_VENDOR: c_int = 0x3053;
const EGL_EXTENSIONS: c_int = 0x3055;

type GbmCreateDevice = unsafe extern "C" fn(c_int) -> *mut c_void;
type GbmDeviceDestroy = unsafe extern "C" fn(*mut c_void);
type EglGetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type EglGetPlatformDisplayExt = unsafe extern "C" fn(c_int, *mut c_void, *const c_int) -> *mut c_void;
type EglInitialize = unsafe extern "C" fn(*mut c_void, *mut c_int, *mut c_int) -> u32;
type EglTerminate = unsafe extern "C" fn(*mut c_void) -> u32;
type EglQueryString = unsafe extern "C" fn(*mut c_void, c_int) -> *const c_char;
type EglGetDisplayDriverName = unsafe extern "C" fn(*mut c_void) -> *const c_char;

/// The library under the first name that loads, kept loaded for the child's short life.
fn library(names: &[&CStr]) -> Option<*mut c_void> {
    // SAFETY: dlopen with a valid C string; a null handle is checked.
    names.iter().map(|name| unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) }).find(|handle| !handle.is_null())
}

/// A function from `handle`, as the type given.
///
/// # Safety
/// `T` must be the function's real signature.
unsafe fn symbol<T: Copy>(handle: *mut c_void, name: &CStr) -> Option<T> {
    // SAFETY: dlsym with a valid handle and C string; a null pointer is checked, and the caller vouches for `T`.
    let found = unsafe { libc::dlsym(handle, name.as_ptr()) };
    (!found.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, T>(&found) })
}

/// What WebKit's web process does first with the GPU: a GBM device on the render node, and EGL started on it.
fn probe() -> Probe {
    let Some(node) = render_node() else { return Probe::NoDevice };
    let shown = node.display().to_string();
    let failed = |step: &str| Probe::Failed(format!("{step} on {shown}"));
    let Ok(path) = CString::new(node.as_os_str().as_encoded_bytes()) else { return failed("an unreadable path") };
    // SAFETY: open with a valid C string; the descriptor is checked and closed below.
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
    if fd < 0 {
        return failed("opening the render node");
    }
    let found = (|| {
        let gbm = library(&[c"libgbm.so.1", c"libgbm.so"]).ok_or("no libgbm")?;
        let egl = library(&[c"libEGL.so.1", c"libEGL.so"]).ok_or("no libEGL")?;
        // SAFETY: the signatures are GBM's and EGL's own (gbm.h, egl.h, eglext.h).
        unsafe {
            let create: GbmCreateDevice = symbol(gbm, c"gbm_create_device").ok_or("no gbm_create_device")?;
            let destroy: GbmDeviceDestroy = symbol(gbm, c"gbm_device_destroy").ok_or("no gbm_device_destroy")?;
            let proc_address: EglGetProcAddress = symbol(egl, c"eglGetProcAddress").ok_or("no eglGetProcAddress")?;
            let initialize: EglInitialize = symbol(egl, c"eglInitialize").ok_or("no eglInitialize")?;
            let terminate: EglTerminate = symbol(egl, c"eglTerminate").ok_or("no eglTerminate")?;
            let query: EglQueryString = symbol(egl, c"eglQueryString").ok_or("no eglQueryString")?;
            let platform_display = proc_address(c"eglGetPlatformDisplayEXT".as_ptr());
            if platform_display.is_null() {
                return Err("no eglGetPlatformDisplayEXT");
            }
            let platform_display: EglGetPlatformDisplayExt = std::mem::transmute_copy(&platform_display);
            let device = create(fd);
            if device.is_null() {
                return Err("making a GBM device");
            }
            let display = platform_display(EGL_PLATFORM_GBM_KHR, device, std::ptr::null());
            let (mut major, mut minor) = (0, 0);
            if display.is_null() || initialize(display, &mut major, &mut minor) == 0 {
                destroy(device);
                return Err("starting EGL");
            }
            let text = |pointer: *const c_char| {
                (!pointer.is_null()).then(|| CStr::from_ptr(pointer).to_string_lossy().into_owned())
            };
            let vendor = text(query(display, EGL_VENDOR)).unwrap_or_default();
            let extensions = text(query(display, EGL_EXTENSIONS)).unwrap_or_default();
            let driver = if extensions.split(' ').any(|name| name == "EGL_MESA_query_driver") {
                let name = proc_address(c"eglGetDisplayDriverName".as_ptr());
                if name.is_null() {
                    None
                } else {
                    let name: EglGetDisplayDriverName = std::mem::transmute_copy(&name);
                    text(name(display))
                }
            } else {
                None
            };
            terminate(display);
            destroy(device);
            Ok((vendor, driver))
        }
    })();
    // SAFETY: the descriptor opened above, closed once.
    unsafe { libc::close(fd) };
    match found {
        Ok((vendor, driver)) => Probe::Answered { node: shown, vendor, driver },
        Err(step) => failed(step),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answered(vendor: &str, driver: Option<&str>) -> Probe {
        Probe::Answered { node: "/dev/dri/renderD128".into(), vendor: vendor.into(), driver: driver.map(Into::into) }
    }

    /// A hardware driver Mesa names keeps the GPU; NVIDIA's, Mesa's software ones, a failed step or a crash turn it
    /// off; no render node leaves it to WebKit, which then shares through memory.
    #[test]
    fn the_gpu_is_kept_only_where_it_makes_the_buffers() {
        let probe = |found: Probe| decide(None, None, move || found).gpu;
        assert!(probe(answered("Mesa Project", Some("iris"))));
        assert!(probe(answered("Mesa Project", Some("radeonsi"))));
        assert!(probe(answered("Mesa Project", None)));
        assert!(!probe(answered("NVIDIA", None)));
        assert!(!probe(answered("Mesa Project", Some("kms_swrast"))));
        assert!(!probe(answered("Mesa Project", Some("swrast"))));
        assert!(!probe(Probe::Failed("starting EGL on /dev/dri/renderD128".into())));
        assert!(probe(Probe::NoDevice));
    }

    /// The person's choice comes first, and WebKit's own variable, set by them, before it; neither asks the GPU.
    #[test]
    fn a_choice_is_kept_without_asking() {
        let never = || -> Probe { panic!("the probe ran") };
        assert!(decide(Some("on"), None, never).gpu);
        assert!(!decide(Some("off"), None, never).gpu);
        assert!(!decide(Some(" OFF "), None, never).gpu);
        assert!(!decide(Some("on"), Some("1"), never).gpu);
        assert!(decide(Some("off"), Some("0"), never).gpu);
        assert!(!decide(Some("auto"), None, || Probe::Failed("x".into())).gpu);
    }

    /// The child's line reads back as what it found.
    #[test]
    fn the_childs_line_reads_back() {
        assert_eq!(parse("none"), Some(Probe::NoDevice));
        assert_eq!(parse("failed starting EGL on /dev/dri/renderD128"), Some(Probe::Failed("starting EGL on /dev/dri/renderD128".into())));
        assert_eq!(parse("answered /dev/dri/renderD128\tMesa Project\tiris"), Some(answered("Mesa Project", Some("iris"))));
        assert_eq!(parse("answered /dev/dri/renderD128\tNVIDIA\t"), Some(answered("NVIDIA", None)));
        assert_eq!(parse("whatever"), None);
    }
}
