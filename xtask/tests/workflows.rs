//! What the CI workflows may do, read from their text.

use std::path::Path;

/// A workflow grants reading only, and a job that writes says so itself; what is
/// downloaded is checked before it is unpacked or run, so never piped onwards.
#[test]
fn workflows_grant_writing_per_job_and_never_unpack_a_stream() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../.github/workflows");
    let mut seen = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        let (_, granted) = text
            .split_once("\npermissions:\n")
            .unwrap_or_else(|| panic!("{}: no workflow-level permissions", path.display()));
        let granted: Vec<&str> = granted
            .lines()
            .take_while(|l| l.starts_with("  "))
            .collect();
        assert_eq!(granted, ["  contents: read"], "{}", path.display());

        let script = text.replace("\\\n", " ");
        for line in script.lines().filter(|l| l.contains("curl ")) {
            let piped = line.split('|').skip(1).map(str::trim_start);
            let runs = |c: &str| ["tar", "sh", "bash", "sudo"].contains(&c);
            assert!(
                !piped.filter_map(|c| c.split_whitespace().next()).any(runs),
                "{}: {line}",
                path.display()
            );
        }
        seen += 1;
    }
    assert!(seen >= 5, "found {seen} workflows");
}
