# mac-app-updater

Lets a Mac app update itself from its GitHub releases. It is for an app that is released as
a signed, notarized disk image: the crate asks GitHub for the newest release, downloads the
image, proves the app inside comes from the same developer, and swaps it in after the app
quit. If anything fails, the old app is put back.

It is the update code of [Stage Manager](https://github.com/eugene-tea/stage-manager), made
into a crate so that other apps can use it. It is written in Rust on
[objc2](https://github.com/madsmtm/objc2) and has no window and no timer: when to check, what
to show and when to install are the app's own business.

## What it does

- **Check.** One GET of `api.github.com/repos/<owner>/<name>/releases/latest`, with no
  cookies, no cache and a fixed language. The request names the app and its version and
  carries nothing about the person or the Mac. Drafts and pre-releases are never offered.
- **Download.** Only the release's own disk image, only from `github.com` and the host its
  downloads redirect to. Any other redirect is refused.
- **Verify.** Before anything is replaced, the app on the image must
  - satisfy the running app's own designated requirement (so the approvals a person gave
    the app, such as the microphone or Accessibility, carry over),
  - be signed with a Developer ID of the same team and have the same bundle ID,
  - be accepted by Gatekeeper as notarized,
  - carry a version strictly newer than the running one.

  Trust is read from the running app's signature when the update happens. No key or team
  ID is compiled in.
- **Swap.** The app quits its normal way and starts a helper: its own executable, already
  running and trusted. The helper waits for the app to exit, checks the copy once more,
  exchanges the two bundles atomically, opens the new one and waits for it to answer with
  the new version. Only then is the old app removed. On any failure the old app goes back
  and is opened again, and a note says why at the next start.

## What the app has to do

Releases:

- Tags are `vX.Y.Z`. Every release carries one disk image of a fixed name
  (`My-App.dmg`) with `My App.app` at its top.
- The app is signed with a Developer ID, notarized and stapled. The disk image is signed
  with the identifier `<bundle ID>.dmg`.

Code:

```rust
use mac_app_updater::{App, Running, check, release::Outcome, updater};

static APP: App = App {
    name: "My App",
    repo: "me/my-app",
    disk_image: "My-App.dmg",
    executable: "my-app",
    version: env!("CARGO_PKG_VERSION"),
    env_prefix: "MY_APP_",
    state_dir: my_state_dir,
    running: ask_the_running_app,
};

fn main() -> std::process::ExitCode {
    mac_app_updater::set_app(&APP);
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(mac_app_updater::HELPER_FLAG) {
        return updater::run_helper(&args[2..]);
    }
    // … the app
}
```

Then, wherever the app decides to:

```rust
// Ask GitHub. `done` runs on the main thread.
check::check(|outcome| match outcome {
    Outcome::Available(release) => offer(release),
    Outcome::UpToDate | Outcome::Failed(_) => {}
});

// The person said yes: download and verify, off the main thread.
updater::prepare(release, |result| match result {
    Ok(prepared) => {
        updater::hand_off(&prepared, true); // open the new version after the swap
        quit_the_app();
    }
    Err(PrepareError::Manual(refusal, disk_image)) => by_hand(refusal, disk_image),
    Err(PrepareError::Failed(failure)) => say(failure.cause), // failure.detail is for the log
});

// On the way out, as the last thing before the process exits:
updater::launch_pending_helper();

// At the next start: what the helper has to say, if an update did not go in.
if let Some(note) = updater::take_note() { say(note.left); }
```

## Every sentence is the app's

The crate shows nothing and words nothing for a person. What happened comes back as a
value: why this copy cannot replace itself (`install::Refusal`), what failed while an
update was made ready (`updater::Failure`, by its `Cause`: for a download that was refused,
what was refused and why), how the helper left things
(`updater::Note`, by its `Left`). The app says each in its own words and its own language.
A `detail` beside a value, and what a type prints with `{}`, are for the log: they may quote
a tool or the system and are not written to be read by a person.

`App::running` is how the helper learns that the new version really runs: it asks the
running app for its process ID and version (over a socket, from a file the app writes when
it is up, or any other way the app has).

## Testing an update without GitHub

Built with the `update-test` feature, the app reads `<PREFIX>UPDATE_VERSION` (a version to
offer in place of GitHub's answer) and `<PREFIX>UPDATE_DMG` (a local disk image in place of
the download), and a locally signed app trusts its own signature. A release is never built
with this feature.

## Building

```bash
make check
```

It needs a Mac with Apple silicon or Intel and the Rust in `rust-toolchain.toml`.

## Licence

MIT. See [LICENSE](LICENSE).
