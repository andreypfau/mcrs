#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "an application has no caller to return an error to"
)]
#![expect(
    clippy::disallowed_methods,
    reason = "a developer tool: its checks are driven by environment variables"
)]
#![cfg_attr(
    test,
    expect(
        clippy::disallowed_macros,
        clippy::disallowed_types,
        reason = "test input is written as JSON"
    )
)]

mod checks;
mod comments;
mod crate_map;
mod debt;
mod example_dependencies;
mod git;
mod keys;
mod metadata;
mod parity;
mod scope;
mod source;
mod trigger;

use scope::Head;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;
use trigger::Trigger;

const DEFAULT_BASE_REF: &str = "origin/main";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["strip-comments"] {
        return strip_comments();
    }
    if args == ["crate-map"] {
        return write_crate_map();
    }
    if args == ["lint-baseline"] {
        return write_lint_baseline();
    }
    if args == ["lint-driver"] {
        return build_lint_driver();
    }
    let trigger = match trigger::from_args(&args) {
        Ok(trigger) => trigger,
        Err(problem) => {
            eprintln!("{problem}\n\n{}", trigger::usage());
            return ExitCode::from(2);
        }
    };
    let root = match checks::root_of(Path::new(".")) {
        Ok(root) => root,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::from(1);
        }
    };
    let head = match resolve_head(&root, trigger) {
        Ok(head) => head,
        Err(problem) => {
            eprintln!("{problem}");
            return ExitCode::from(1);
        }
    };
    let ctx = checks::Context::new(trigger, root.clone(), base_ref(), head);

    let (mut passed, mut failed) = (0, 0);
    let mut driver: Option<checks::Outcome> = None;
    for &check in trigger::checks(trigger) {
        let started = Instant::now();
        let outcome = if check.compiles_workspace() {
            match driver.get_or_insert_with(|| checks::build_lint_driver(&root)) {
                Ok(_) => ctx.run(check),
                Err(problem) => Err(problem.clone()),
            }
        } else {
            ctx.run(check)
        };
        let seconds = started.elapsed().as_secs_f32();
        let name = check.name();
        match outcome {
            Ok(detail) => {
                passed += 1;
                let line = if detail.is_empty() {
                    format!("{name}: ok ({seconds:.1}s)")
                } else {
                    one_line(&format!("{name}: ok ({seconds:.1}s): {detail}"))
                };
                println!("{line}");
                let notice = (!detail.is_empty())
                    .then(|| format!("::notice title={name}::{}", escape_data(&detail)));
                publish(&line, notice);
            }
            Err(message) => {
                failed += 1;
                let line = one_line(&format!("{name}: FAILED ({seconds:.1}s): {message}"));
                println!("{line}");
                publish(
                    &line,
                    Some(format!("::error title={name}::{}", escape_data(&message))),
                );
            }
        }
    }
    println!("checks: {passed} passed, {failed} failed");
    if failed == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn strip_comments() -> ExitCode {
    let stripped = checks::root_of(Path::new(".")).and_then(|root| comments::strip_tree(&root));
    match stripped {
        Ok(changed) => {
            println!("removed the comments of {changed} files; run cargo fmt --all");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(1)
        }
    }
}

fn write_crate_map() -> ExitCode {
    let written = checks::root_of(Path::new(".")).and_then(|root| crate_map::write(&root));
    match written {
        Ok(count) => {
            println!("wrote docs/crates.md with {count} crates");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(1)
        }
    }
}

fn build_lint_driver() -> ExitCode {
    match checks::root_of(Path::new(".")).and_then(|root| checks::build_lint_driver(&root)) {
        Ok(_) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(1)
        }
    }
}

fn write_lint_baseline() -> ExitCode {
    let written = checks::root_of(Path::new(".")).and_then(|root| debt::write(&root));
    match written {
        Ok(summary) => {
            println!("wrote the lint baseline: {summary}");
            ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::from(1)
        }
    }
}

fn base_ref() -> String {
    std::env::var("CHECKS_BASE_REF")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_BASE_REF.to_owned())
}

fn resolve_head(root: &Path, trigger: Trigger) -> Result<Head, String> {
    if matches!(trigger, Trigger::Edit | Trigger::Commit) {
        return Ok(Head::Worktree);
    }
    let sha = git::text(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
        .map_err(|_| "HEAD is not a commit".to_owned())?;
    Ok(Head::Commit(sha.trim().to_owned()))
}

fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() {
                c.escape_default().to_string()
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn escape_data(text: &str) -> String {
    text.replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn escape_property(text: &str) -> String {
    escape_data(text).replace(':', "%3A").replace(',', "%2C")
}

fn append_summary(text: &str) {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        return;
    }
    if let Some(path) = std::env::var_os("GITHUB_STEP_SUMMARY") {
        let written = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(&path)
            .and_then(|mut file| writeln!(file, "{text}\n"));
        if let Err(e) = written {
            eprintln!("could not append to the job summary: {e}");
        }
    }
}

fn publish(line: &str, annotation: Option<String>) {
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        return;
    }
    append_summary(line);
    if let Some(annotation) = annotation {
        println!("{annotation}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn annotation_data_cannot_end_its_command_early_or_start_another() {
        let escaped = escape_data("100% done\r\n::error title=x::forged");
        assert!(!escaped.contains(['\r', '\n']), "{escaped}");
        assert_eq!(escaped, "100%25 done%0D%0A::error title=x::forged");
    }

    #[test]
    fn annotation_properties_also_escape_the_characters_that_delimit_them() {
        assert_eq!(escape_property("a,b:c%\n"), "a%2Cb%3Ac%25%0A");
    }

    #[test]
    fn a_path_cannot_start_a_workflow_command_on_the_printed_line() {
        let printed = one_line("size: FAILED (0.1s): a\n::add-mask::x\r\u{1b}[0m b.txt");
        assert!(!printed.contains(|c: char| c.is_control()), "{printed}");
        assert_eq!(
            printed,
            "size: FAILED (0.1s): a\\n::add-mask::x\\r\\u{1b}[0m b.txt"
        );
    }
}
