//! Third-party Java in a container: KoSIT's validator and the Saxon-HE inside
//! its jar, the oracles of `tests/kosit_gate.rs` and `tests/ferd_gate.rs`.
//!
//! The code is downloaded, so the container gets no network, a read-only file
//! system and read-only inputs, and answers on standard output.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{REQUIRE, require};

/// A JRE, pinned by digest; CI pulls the same reference (asserted below).
pub const IMAGE: &str = "eclipse-temurin:21-jre@sha256:29a28010cbba870b62ada5c495c258393aef8476c9ba886059de4901024bbd6b";

/// The jar inside the container, under the corpus mount.
pub const JAR: &str = "/ref/kosit-validator/validator-1.6.3-standalone.jar";

/// The `docker` arguments: `/ref` is the reference corpus, `/in` the documents,
/// `/tmp` the only writable place.
fn arguments(root: &Path, input: &Path, script: &str) -> Vec<String> {
    let mount = |from: &Path, to: &str| format!("{}:{to}:ro", from.display());
    [
        "run",
        "--rm",
        "--network=none",
        "--read-only",
        "--tmpfs=/tmp:exec",
        "--cap-drop=ALL",
        "--security-opt=no-new-privileges",
        "--volume",
        &mount(root, "/ref"),
        "--volume",
        &mount(input, "/in"),
        IMAGE,
        "sh",
        "-ec",
        script,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// Run `script` over `documents`, which it finds as `/in/0000.xml` onwards, and
/// return its standard output; `None` when the corpus or Docker is missing.
///
/// # Panics
/// When the script fails, or when [`REQUIRE`] forbids skipping.
pub fn run<'a>(
    suite: &str,
    documents: impl IntoIterator<Item = &'a [u8]>,
    script: &str,
) -> Option<String> {
    let root = require(suite)?;
    let docker = Command::new("docker")
        .arg("info")
        .output()
        .is_ok_and(|o| o.status.success());
    if !docker {
        assert!(
            std::env::var_os(REQUIRE).is_none(),
            "{suite} needs a running Docker and {REQUIRE} is set, so skipping is not permitted"
        );
        eprintln!("note: {suite} SKIPPED — no running Docker");
        return None;
    }
    let input = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("java-{suite}"));
    let _ = std::fs::remove_dir_all(&input);
    std::fs::create_dir_all(&input).expect("the target directory is writable");
    for (i, bytes) in documents.into_iter().enumerate() {
        std::fs::write(input.join(format!("{i:04}.xml")), bytes).expect("written");
    }
    let root = root.canonicalize().expect("the corpus exists");
    let out = Command::new("docker")
        .args(arguments(&root, &input, script))
        .output()
        .expect("docker runs");
    assert!(
        out.status.success(),
        "{suite}: {}\n{}",
        String::from_utf8_lossy(&out.stderr),
        String::from_utf8_lossy(&out.stdout)
    );
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[test]
fn the_container_is_pinned_and_isolated() {
    let (name, digest) = IMAGE.split_once("@sha256:").expect("a digest");
    assert!(name.contains(':'), "a tag names what the digest is");
    assert!(digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()));
    let args = arguments(Path::new("/a"), Path::new("/b"), "true");
    assert!(args.iter().any(|a| a == "--network=none"));
    assert!(args.iter().any(|a| a == "--read-only"));
    let mounts: Vec<_> = args.iter().filter(|a| a.starts_with("/")).collect();
    assert_eq!(mounts.len(), 2);
    assert!(mounts.iter().all(|m| m.ends_with(":ro")), "{mounts:?}");
    let ci = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.github/workflows/ci.yml");
    if let Ok(ci) = std::fs::read_to_string(ci) {
        assert!(
            ci.contains(&format!("docker pull {IMAGE}")),
            "CI pulls the image"
        );
    }
}
