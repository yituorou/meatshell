//! Where the remote desktop gets its H.264 decoder.
//!
//! The graphics pipeline sends AVC for anything that moves, and decoding it
//! needs OpenH264 — Cisco's implementation, the one every RDP client uses. It
//! is not linked in: the library is shipped as a file next to the app (or found
//! where a distribution installed it) and loaded at runtime.
//!
//! That is deliberate. Cisco's prebuilt binaries carry the patent coverage for
//! H.264; a build compiled from source carries only the BSD license and leaves
//! the patent question to whoever distributes it. Loading their binary keeps the
//! released installers on the covered side of that line, which is why the
//! packaging steps put `libopenh264` into the bundle instead of compiling it.
//!
//! Every candidate goes through IronRDP's `from_library_path`, which checks the
//! file's SHA-256 against the hashes of Cisco's published releases. A library
//! built by someone else — a distribution package, a hand-rolled build — is
//! refused rather than loaded, so this can point at a system path without
//! betting that whatever sits there is trustworthy.

use std::path::{Path, PathBuf};

use ironrdp_egfx::decode::{H264Decoder, OpenH264Decoder};

/// What Cisco's own archives call the library once unpacked, renamed to the
/// plain library name the loader expects.
const LIBRARY_NAME: &str = if cfg!(windows) {
    "openh264.dll"
} else if cfg!(target_os = "macos") {
    "libopenh264.dylib"
} else {
    "libopenh264.so.8"
};

/// The decoder, or `None` when no usable library was found.
///
/// `None` is not a failure: the session falls back to RemoteFX, which is what
/// a server without hardware encoding picks anyway. It only means the coded
/// path that video and fast scrolling use is missing, and the log says so once.
pub(crate) fn decoder() -> Option<Box<dyn H264Decoder>> {
    for path in candidates() {
        match OpenH264Decoder::from_library_path(&path) {
            Ok(decoder) => {
                tracing::info!("rdp: H.264 decoder from {}", path.display());
                return Some(Box::new(decoder));
            }
            // Expected for the system paths of a distribution that packages
            // OpenH264 itself: right file, not Cisco's build, so refused.
            Err(error) => {
                tracing::debug!("rdp: {} is not a Cisco OpenH264 build: {error}", path.display());
            }
        }
    }
    tracing::warn!(
        "rdp: no OpenH264 library ({LIBRARY_NAME}), so the pipeline is limited to RemoteFX"
    );
    None
}

/// Every place the library may live, most specific first.
fn candidates() -> Vec<PathBuf> {
    let from_env = std::env::var_os("MEATSHELL_OPENH264").map(PathBuf::from);
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    let ordered = order(from_env, exe_dir.as_deref(), cfg!(target_os = "macos"));
    ordered
}

/// The candidate list, as a function of what the environment says.
///
/// Split out so the order can be checked without a filesystem: the session
/// configuration and the bundle come before anything the system installed,
/// because the bundled one is the build the installer was tested with.
fn order(from_env: Option<PathBuf>, exe_dir: Option<&Path>, macos: bool) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = from_env {
        paths.push(path);
    }
    if let Some(dir) = exe_dir {
        paths.push(dir.join(LIBRARY_NAME));
        if macos {
            // A `.app` keeps its binary in Contents/MacOS and everything it
            // ships alongside in Contents/Resources.
            paths.push(dir.join("..").join("Resources").join(LIBRARY_NAME));
        }
    }
    for dir in system_dirs(macos) {
        paths.push(Path::new(dir).join(LIBRARY_NAME));
    }
    // The same place can be reached two ways (`/usr/lib` twice, an env override
    // naming the bundled file); one attempt each is enough.
    let mut seen = Vec::new();
    paths.retain(|path| {
        if seen.contains(path) {
            return false;
        }
        seen.push(path.clone());
        true
    });
    paths
}

/// Where a distribution or a package manager would have put OpenH264.
fn system_dirs(macos: bool) -> &'static [&'static str] {
    let _ = macos;
    #[cfg(target_os = "macos")]
    {
        &[
            // A distribution build is refused by the hash check anyway, but an
            // official binary dropped in by hand is a real possibility.
            "/opt/homebrew/lib",
            "/usr/local/lib",
            "/opt/local/lib",
        ]
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        &[
            // Where the .deb, the .rpm-style AUR package and the Flatpak put
            // the copy that came with the build.
            "/usr/lib/meatshell",
            "/usr/lib64/meatshell",
            "/app/lib", // Flatpak
            // Then wherever a distribution packages OpenH264 itself.
            "/usr/lib/x86_64-linux-gnu",
            "/usr/lib/aarch64-linux-gnu",
            "/usr/lib64",
            "/usr/lib",
            "/usr/local/lib",
        ]
    }
    #[cfg(windows)]
    {
        // Windows has no system library directory worth searching: the DLL is
        // either next to the executable or the user set the variable.
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bundled file has to win. An old OpenH264 installed by someone else
    /// would otherwise shadow the build the installer was tested with.
    #[test]
    fn the_bundle_comes_before_anything_installed() {
        let dir = Path::new("/opt/meatshell");
        let found = order(None, Some(dir), false);

        assert_eq!(found.first(), Some(&dir.join(LIBRARY_NAME)));
    }

    /// A session can be pointed at a library somewhere else entirely — a
    /// developer's build, a newer release — and that has to win outright.
    #[test]
    fn the_variable_overrides_everything() {
        let chosen = PathBuf::from("/tmp/custom/libopenh264.so.8");
        let found = order(Some(chosen.clone()), Some(Path::new("/opt/meatshell")), false);

        assert_eq!(found.first(), Some(&chosen));
    }

    /// Inside a `.app` the resources sit next to the binary's folder, not in it.
    #[test]
    fn a_bundle_is_searched_through_its_resources() {
        let dir = Path::new("/Applications/meatshell.app/Contents/MacOS");
        let found = order(None, Some(dir), true);

        let resources = dir.join("..").join("Resources").join(LIBRARY_NAME);
        assert!(
            found.contains(&resources),
            "the library shipped inside the bundle was never looked for: {found:?}"
        );
    }

    /// The system paths are a fallback, so they may only come after the app's
    /// own copy — and each may only be tried once.
    #[test]
    fn installed_copies_are_tried_last_and_only_once() {
        let dir = Path::new("/opt/meatshell");
        let found = order(None, Some(dir), false);

        let first_installed = found
            .iter()
            .position(|path| path.parent() != Some(dir))
            .expect("the app's own copy should not be the only candidate");
        assert!(first_installed > 0, "the bundle was not tried first");

        let mut sorted = found.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), found.len(), "a path is tried twice: {found:?}");
    }

    /// Loading a real library is the part no CI run can check — Cisco's binary
    /// is not in the repository. Point `MEATSHELL_OPENH264` at one to exercise
    /// it; without the variable this asserts nothing and passes.
    #[test]
    fn a_library_that_is_pointed_at_is_actually_loaded() {
        let Ok(path) = std::env::var("MEATSHELL_OPENH264") else {
            return;
        };
        assert!(
            Path::new(&path).is_file(),
            "MEATSHELL_OPENH264 names a file that is not there: {path}"
        );

        let decoder = super::decoder();
        assert!(
            decoder.is_some(),
            "the pointed-at library was not loaded, so the session would fall back to RemoteFX"
        );
    }

    /// The hash check is the reason a system path is safe to probe: a library
    /// that is not one of Cisco's builds must be refused, not loaded.
    #[test]
    fn a_library_that_is_not_ciscos_is_refused() {
        // Any shared library that ships with the OS will do as the wrong one.
        let not_openh264 = ["/usr/lib/libSystem.B.dylib", "/usr/lib/libz.so.1", "/usr/lib/libc.so.6"]
            .into_iter()
            .find(|path| Path::new(path).is_file());
        let Some(wrong) = not_openh264 else {
            return;
        };

        assert!(
            OpenH264Decoder::from_library_path(Path::new(wrong)).is_err(),
            "{wrong} was loaded as an H.264 decoder"
        );
    }
}
