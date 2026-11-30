use std::process::Command;

fn git(arguments: &[&str]) -> Option<String> {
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
    .filter(|sha| !sha.is_empty())
    .or_else(|| git(&["rev-parse", "HEAD"]))
    .unwrap_or_else(|| "UNKNOWN".to_string());

  for path in head_path.iter().chain(&branch_path) {
    println!("cargo:rerun-if-changed={path}");
  }

  println!("cargo:rerun-if-env-changed=GIT_SHA");
  println!("cargo:rustc-env=GIT_SHA={sha}");
}
