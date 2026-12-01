use crate::scope::Head;
use crate::source;
use std::path::Path;

const SHOWN: usize = 20;

const GENERATED: [&str; 4] = [
    "Cargo.lock",
    "gradlew",
    "gradlew.bat",
    "gradle-wrapper.properties",
];

fn is_exempt(path: &str) -> bool {
    path.split('/').any(|segment| segment == "examples")
        || GENERATED.contains(&source::file_name(path))
}

fn code_files(repo: &Path, head: &Head) -> Result<source::Files, String> {
    let mut paths = source::files(repo, head)?;
    paths.retain(|path| {
        let name = source::file_name(path);
        !is_exempt(path)
            && (!name.contains('.') || xtask_comments::is_code(path))
            && (*head != Head::Worktree || repo.join(path).is_file())
    });
    source::read_files(repo, head, &paths)
}

pub fn check(repo: &Path, head: &Head) -> Result<String, String> {
    let files = code_files(repo, head)?;
    let mut found = Vec::new();
    for (path, text) in &files {
        for range in xtask_comments::comments(path, text) {
            found.push(format!(
                "{path}:{}",
                xtask_comments::line_number(text, range.start)
            ));
        }
    }
    if found.is_empty() {
        return Ok(String::new());
    }
    let mut message = format!(
        "{} comments outside examples/ other than // SAFETY: notes; remove them, or run cargo run -p xtask -- strip-comments:",
        found.len()
    );
    for at in found.iter().take(SHOWN) {
        message.push_str("\n  ");
        message.push_str(at);
    }
    if found.len() > SHOWN {
        message.push_str(&format!("\n  and {} more", found.len() - SHOWN));
    }
    Err(message)
}

pub fn strip_tree(repo: &Path) -> Result<usize, String> {
    let files = code_files(repo, &Head::Worktree)?;
    let mut changed = 0;
    for (path, text) in &files {
        let ranges = xtask_comments::comments(path, text);
        if ranges.is_empty() {
            continue;
        }
        std::fs::write(repo.join(path), xtask_comments::strip(text, &ranges))
            .map_err(|e| format!("could not write {path}: {e}"))?;
        changed += 1;
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn examples_and_generated_files_keep_their_comments() {
        assert!(is_exempt("examples/a.rs"), "an example explains itself");
        assert!(is_exempt("tools/x/gradlew"), "a generated file is not ours");
        assert!(
            !is_exempt("crates/a/src/lib.rs"),
            "library code has no comments"
        );
    }
}
