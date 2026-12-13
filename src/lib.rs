//! Lets a Mac app that is released on GitHub as a signed, notarized disk image update itself.
//!
//! - [`check`] asks GitHub for the newest release, sending nothing about the person or the
//!   Mac, and [`release`] decides what the answer means.
//! - [`updater`] downloads the release's disk image from GitHub only, proves that the app
//!   inside is signed by the same developer as the running one, notarized and newer
//!   ([`install`] holds those rules), and hands the swap to a helper process that runs
//!   after the app quit. The helper puts the old app back if anything fails.
//!
//! When to check, what to show and when to install are the app's own business: the crate
//! has no timer and no window, and no sentence meant for a person. What happened comes back
//! as a value ([`install::Refusal`], [`updater::Failure`], [`updater::Note`]) for the app to
//! say in its own words; a `detail` beside one, and what a type prints, are for the log.
//!
//! An app says who it is once, before anything else here is called ([`set_app`]), and runs
//! [`updater::run_helper`] when it is started with [`HELPER_FLAG`] as its first argument.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

pub mod check;
pub mod install;
pub mod release;
pub mod updater;

/// The first argument of the app's executable when it is started as the helper that swaps
/// the apps; the words after it go to [`updater::run_helper`].
pub const HELPER_FLAG: &str = "--update-helper";

/// The app that updates itself: one per process.
#[derive(Debug)]
pub struct App {
    /// Its name as people read it, which is also its bundle's name without `.app`:
    /// `Stage Manager`.
    pub name: &'static str,
    /// Its repository on GitHub, owner and name: `eugene-tea/stage-manager`. Releases are
    /// tagged `vX.Y.Z`.
    pub repo: &'static str,
    /// The disk image every release carries: `Stage-Manager.dmg`. It holds the app's bundle
    /// at its top and is signed with the identifier `<bundle ID>.dmg`.
    pub disk_image: &'static str,
    /// The executable's name in the bundle's `Contents/MacOS`: `stage-manager`. Started with
    /// no argument it is the app; with any, a tool of the app's.
    pub executable: &'static str,
    /// The running app's version: its own `env!("CARGO_PKG_VERSION")`.
    pub version: &'static str,
    /// What the environment variables of the app's own start with (`STAGE_MANAGER_`): an
    /// app opened again after an update gets them and `RUST_LOG`, and no others. The two a
    /// build with the `update-test` feature reads are `<prefix>UPDATE_VERSION` (the version
    /// a check offers without asking GitHub) and `<prefix>UPDATE_DMG` (a local disk image
    /// in place of the download).
    pub env_prefix: &'static str,
    /// The folder the helper leaves its note in when an update did not go in
    /// ([`updater::take_note`] reads it at the next start).
    pub state_dir: fn() -> PathBuf,
    /// Asks the app that runs now who it is, waiting at most this long for the answer. The
    /// helper calls it after it opened the new version, and takes the update as installed
    /// only when a process other than the old one answers with the new version.
    pub running: fn(Duration) -> Option<Running>,
}

/// The answer of a running app ([`App::running`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Running {
    pub pid: u32,
    pub version: String,
}

static APP: OnceLock<&'static App> = OnceLock::new();

/// Says which app this process is. Called once, first: a second call changes nothing.
pub fn set_app(app: &'static App) {
    let _ = APP.set(app);
}

/// The app this process is.
///
/// # Panics
///
/// When [`set_app`] was never called: a mistake in the app's start, not something that can
/// happen to a person using it.
pub fn app() -> &'static App {
    #[cfg(test)]
    {
        APP.get_or_init(|| &EXAMPLE)
    }
    #[cfg(not(test))]
    {
        APP.get().expect("mac_app_updater::set_app is called before anything else")
    }
}

/// What the tests update.
#[cfg(test)]
static EXAMPLE: App = App {
    name: "Example App",
    repo: "example/example-app",
    disk_image: "Example-App.dmg",
    executable: "example-app",
    version: "1.1.0",
    env_prefix: "EXAMPLE_APP_",
    state_dir: std::env::temp_dir,
    running: |_| None,
};

/// The names made of an [`App`]'s, put together once.
struct Names {
    bundle: String,
    work_dir: String,
    repo_url: String,
    latest_url: String,
    releases_url: String,
    asset_prefix: String,
    download_dir_prefix: String,
    executable_in_bundle: String,
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let app = app();
        Names {
            bundle: format!("{}.app", app.name),
            work_dir: format!(".{} update", app.name),
            repo_url: format!("https://github.com/{}", app.repo),
            latest_url: format!("https://api.github.com/repos/{}/releases/latest", app.repo),
            releases_url: format!("https://github.com/{}/releases", app.repo),
            asset_prefix: format!("https://github.com/{}/releases/download/", app.repo),
            download_dir_prefix: format!("{}-update.", app.executable),
            executable_in_bundle: format!("Contents/MacOS/{}", app.executable),
        }
    })
}

/// The app bundle's name (`Stage Manager.app`); an update only ever replaces a bundle of
/// this name.
pub fn bundle_name() -> &'static str {
    &names().bundle
}

/// The hidden working folder beside the installed app (the same volume, so the swap is a
/// rename): `.Stage Manager update`.
pub fn work_dir() -> &'static str {
    &names().work_dir
}

/// The repository's web page.
pub fn repo_url() -> &'static str {
    &names().repo_url
}

/// The newest-release endpoint (drafts and pre-releases never show there).
pub fn latest_url() -> &'static str {
    &names().latest_url
}

/// The page of every release.
pub fn releases_url() -> &'static str {
    &names().releases_url
}

/// Where every release's assets are: `<prefix><tag>/<disk image>`.
pub fn asset_prefix() -> &'static str {
    &names().asset_prefix
}

/// What the name of an update's private temporary folder starts with.
pub(crate) fn download_dir_prefix() -> &'static str {
    &names().download_dir_prefix
}

/// The executable's path inside a bundle of the app.
pub(crate) fn executable_in_bundle() -> &'static str {
    &names().executable_in_bundle
}

/// The per-user temporary folder (`confstr(_CS_DARWIN_USER_TEMP_DIR)`, which is what
/// `$TMPDIR` normally points at). Asked of the system first, so the app opened by
/// LaunchServices and a tool of its started from any shell agree on it.
pub(crate) fn user_temp_dir() -> PathBuf {
    let mut buf = [0 as libc::c_char; 1024];
    // SAFETY: `buf` is a valid writable buffer of the length passed.
    let n = unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, buf.as_mut_ptr(), buf.len()) };
    if n > 0 && n <= buf.len() {
        // SAFETY: confstr wrote a NUL-terminated string that fits in `buf`.
        let s = unsafe { std::ffi::CStr::from_ptr(buf.as_ptr()) };
        if let Ok(s) = s.to_str() {
            return PathBuf::from(s);
        }
    }
    std::env::var_os("TMPDIR").map_or_else(|| PathBuf::from("/tmp"), PathBuf::from)
}
