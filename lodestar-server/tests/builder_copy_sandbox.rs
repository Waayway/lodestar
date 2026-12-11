//! Whether the real `nix copy --derivation` (the client half of `RemoteBuilder::build`'s new
//! copy step) runs under `Access::Builder`'s existing Landlock ruleset: no local build sandbox
//! is nested (unlike `nix build`, which this repo's own agent environment cannot run confined -
//! see `untrusted_flake.rs`), so this one is cheap to run for real. The target is a `local`
//! chroot store standing in for the real `ssh-ng://` builder, with no network needed. Skipped,
//! with a note, where no working `nix` is on PATH.

use std::path::PathBuf;
use std::process::Command as StdCommand;

use lodestar_server::nix_sandbox::{Access, NixSandbox};
use tokio::process::Command;

fn real_nix() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let nix = std::env::split_paths(&path)
        .map(|dir| dir.join("nix"))
        .find(|candidate| candidate.is_file())?;
    let works = StdCommand::new(&nix)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    if works {
        Some(nix)
    } else {
        eprintln!("skipped: {} does not run", nix.display());
        None
    }
}

/// The `drvPath` of a trivial derivation, evaluated unconfined (evaluation's own sandboxing is
/// covered by `untrusted_flake.rs`; this test is only about the copy step that follows it).
fn trivial_drv(nix: &std::path::Path, flake: &std::path::Path) -> String {
    std::fs::write(
        flake.join("flake.nix"),
        r#"{
  outputs = { self }: {
    x = derivation {
      name = "trivial";
      system = "x86_64-linux";
      builder = "/bin/sh";
      args = [ "-c" "echo hi > $out" ];
    };
  };
}
"#,
    )
    .unwrap();
    let eval = StdCommand::new(nix)
        .args(["--extra-experimental-features", "nix-command flakes"])
        .args(["eval", "--raw", ".#x.drvPath"])
        .current_dir(flake)
        .output()
        .unwrap();
    assert!(eval.status.success(), "{eval:?}");
    String::from_utf8_lossy(&eval.stdout).trim().to_string()
}

#[tokio::test]
async fn a_derivation_is_copied_to_a_chroot_store_under_access_builder() {
    let Some(nix) = real_nix() else {
        eprintln!("skipped: no working nix on PATH");
        return;
    };
    let root = tempfile::tempdir().unwrap();
    let flake = root.path().join("flake");
    std::fs::create_dir(&flake).unwrap();
    let drv = trivial_drv(&nix, &flake);

    // The builder store is remote (`ssh-ng://…`) in production and never touches a local path
    // Landlock would need to allow; this chroot store is a local stand-in for it, so only the
    // test's own sandbox (never `nix_sandbox.rs`'s `READ_DIRECTORIES`) needs to allow writing to
    // it.
    let store_root = root.path().join("builder-store");
    std::fs::create_dir(&store_root).unwrap();
    let store = format!("local?root={}", store_root.display());

    let sandbox = NixSandbox::new(root.path().join("state/nix-sandbox")).also_allow(&store_root);
    let mut command = Command::new(&nix);
    command
        .args(["--extra-experimental-features", "nix-command flakes"])
        .args(["copy", "--derivation", "--to", &store, &drv])
        .current_dir(&flake);
    let _ruleset = sandbox
        .confine(&mut command, &flake, Access::Builder { key: None })
        .unwrap();
    let output = command.output().await.unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let info = StdCommand::new(&nix)
        .args(["--extra-experimental-features", "nix-command"])
        .args(["path-info", "--store", &store, &drv])
        .output()
        .unwrap();
    assert!(info.status.success(), "{info:?}");
}
