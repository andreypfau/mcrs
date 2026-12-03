use std::fs;
use std::path::Path;

use rustc_data_structures::fx::FxHashMap;

pub struct PathPackages {
    by_crate: FxHashMap<String, String>,
}

impl PathPackages {
    pub fn read(lock_file: &Path) -> PathPackages {
        let by_crate = fs::read_to_string(lock_file)
            .map(|text| parse(&text))
            .unwrap_or_default();
        PathPackages { by_crate }
    }

    pub fn package_of(&self, crate_name: &str) -> Option<&str> {
        self.by_crate.get(crate_name).map(String::as_str)
    }
}

fn parse(lock: &str) -> FxHashMap<String, String> {
    lock.split("[[package]]")
        .skip(1)
        .filter(|entry| !entry.lines().any(|line| line.starts_with("source = ")))
        .filter_map(|entry| {
            entry.lines().find_map(|line| {
                line.strip_prefix("name = \"")
                    .and_then(|rest| rest.strip_suffix('"'))
            })
        })
        .map(|package| (package.replace('-', "_"), package.to_owned()))
        .collect()
}
