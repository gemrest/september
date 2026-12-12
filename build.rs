use std::{path::Path, process::Command};

fn git(arguments: &[&str]) -> Option<String> {
  // An unpacked crate can sit inside an unrelated Git checkout.
  if !Path::new(".git").exists() {
    return None;
  }

  let output = Command::new("git").args(arguments).output().ok()?;
  let text = String::from_utf8(output.stdout).ok()?.trim().to_string();

  (output.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
  // Asking Git for these paths keeps them correct in worktrees, where `.git`
  // is a file and branch references live in the main checkout.
  let head_path = git(&["rev-parse", "--git-path", "HEAD"]);
  let branch_path = git(&["symbolic-ref", "--quiet", "HEAD"])
    .and_then(|branch| git(&["rev-parse", "--git-path", &branch]));
  let sha = std::env::var("GIT_SHA")
    .ok()
    .filter(|sha| !sha.is_empty() && sha != "UNKNOWN")
    .or_else(|| git(&["rev-parse", "HEAD"]));
  let tag = concat!("v", env!("CARGO_PKG_VERSION"));
  let (revision, label) = match sha.as_deref() {
    Some(sha) => (sha, sha.get(..5).unwrap_or(sha)),
    None => (tag, tag),
  };

  for path in head_path.iter().chain(&branch_path) {
    println!("cargo:rerun-if-changed={path}");
  }

  println!("cargo:rerun-if-env-changed=GIT_SHA");
  println!("cargo:rustc-env=SOURCE_REVISION={revision}");
  println!("cargo:rustc-env=SOURCE_LABEL={label}");
}
