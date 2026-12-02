#![expect(
    clippy::disallowed_methods,
    reason = "a build script reads the variables cargo sets for it"
)]

use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

const WEB_ASSETS: [&str; 8] = [
    "minecraft/version.json",
    "mcrs/block_definition",
    "mcrs/block_entity_model",
    "mcrs/entity",
    "mcrs/item_definition",
    "mcrs/light_color",
    "mcrs/item_light",
    "mcrs/datapacks",
];

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    let out =
        PathBuf::from(std::env::var("OUT_DIR").map_err(io::Error::other)?).join("web_assets.bin");

    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() != Ok("wasm32") {
        return std::fs::write(&out, []);
    }

    let assets = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").map_err(io::Error::other)?)
        .ancestors()
        .nth(2)
        .ok_or_else(|| io::Error::other("the crate sits two levels below the workspace root"))?
        .join("assets");

    let mut blob = Vec::new();
    let mut files = 0usize;
    for read in WEB_ASSETS {
        let path = assets.join(read);
        println!("cargo:rerun-if-changed={}", path.display());
        pack(&assets, &path, &mut blob, &mut files)?;
    }

    let mut encoder = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    encoder.write_all(&blob)?;
    let compressed = encoder.finish()?;
    println!(
        "cargo:warning=baked {files} asset files, {} MB raw, {} MB deflated",
        blob.len() / 1_000_000,
        compressed.len() / 1_000_000
    );
    std::fs::write(&out, compressed)
}

fn pack(assets: &Path, path: &Path, blob: &mut Vec<u8>, files: &mut usize) -> io::Result<()> {
    if path.is_dir() {
        let Ok(entries) = std::fs::read_dir(path) else {
            return Ok(());
        };
        let mut children: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        children.sort();
        for child in children {
            pack(assets, &child, blob, files)?;
        }
        return Ok(());
    }
    let name = path
        .strip_prefix(assets)
        .map_err(io::Error::other)?
        .to_str()
        .ok_or_else(|| io::Error::other("an asset path is not UTF-8"))?
        .replace('\\', "/");
    let bytes = std::fs::read(path)?;
    blob.extend_from_slice(&(name.len() as u32).to_le_bytes());
    blob.extend_from_slice(name.as_bytes());
    blob.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    blob.extend_from_slice(&bytes);
    *files += 1;
    Ok(())
}
