use crate::metadata::{Kind, Workspace};
use crate::scope::{self, Head, Scope};
use crate::trigger::{Check, Trigger};
use crate::{keys, parity};
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub type Outcome = Result<String, String>;

fn is_actions(value: Option<&str>) -> bool {
    value == Some("true")
}

const WASM32_PACKAGES: [&str; 11] = [
    "mcrs_minecraft_protocol",
    "mcrs_minecraft_protocol_game",
    "mcrs_minecraft_wire",
    "mcrs_minecraft_keys",
    "mcrs_minecraft_anvil",
    "mcrs_minecraft_registry_catalog",
    "mcrs_minecraft_game_rule",
    "mcrs_minecraft_predicate",
    "mcrs_minecraft_enchantment",
    "mcrs_minecraft_loot",
    "mcrs_minecraft_biome_file",
];

const NO_STD_PACKAGES: [&str; 23] = [
    "mcrs_command",
    "mcrs_minecraft_bedrock_wire",
    "mcrs_minecraft_block_break",
    "mcrs_minecraft_brain",
    "mcrs_minecraft_chat",
    "mcrs_minecraft_client_widget",
    "mcrs_minecraft_container_click",
    "mcrs_minecraft_container_gesture",
    "mcrs_minecraft_attack_cooldown",
    "mcrs_minecraft_damage",
    "mcrs_minecraft_entity_key",
    "mcrs_minecraft_fog",
    "mcrs_minecraft_goal_world",
    "mcrs_minecraft_goals",
    "mcrs_minecraft_inventory_click",
    "mcrs_minecraft_inventory_player",
    "mcrs_minecraft_inventory_transaction",
    "mcrs_minecraft_pose",
    "mcrs_minecraft_swing",
    "mcrs_molang",
    "mcrs_molang_wgsl",
    "mcrs_raknet",
    "mcrs_voxel",
];

const NO_BEVY_PACKAGES: [&str; 148] = [
    "mcrs_command",
    "mcrs_engine_cell",
    "mcrs_engine_link",
    "mcrs_engine_muxer",
    "mcrs_engine_store",
    "mcrs_minecraft_anvil",
    "mcrs_minecraft_banner_pattern",
    "mcrs_minecraft_bedrock_protocol",
    "mcrs_minecraft_bedrock_protocol_game",
    "mcrs_minecraft_bedrock_wire",
    "mcrs_minecraft_bedrock_wire_macros",
    "mcrs_minecraft_bench_support",
    "mcrs_minecraft_biome",
    "mcrs_minecraft_biome_file",
    "mcrs_minecraft_block",
    "mcrs_minecraft_block_break",
    "mcrs_minecraft_block_entity",
    "mcrs_minecraft_block_predicate",
    "mcrs_minecraft_block_transformer",
    "mcrs_minecraft_brain",
    "mcrs_minecraft_chat",
    "mcrs_minecraft_chat_client",
    "mcrs_minecraft_chunk",
    "mcrs_minecraft_container_click",
    "mcrs_minecraft_container_gesture",
    "mcrs_minecraft_creative_content",
    "mcrs_minecraft_creative_report",
    "mcrs_minecraft_client_jar",
    "mcrs_minecraft_client_options",
    "mcrs_minecraft_client_recorder",
    "mcrs_minecraft_client_widget",
    "mcrs_minecraft_goal_world",
    "mcrs_minecraft_goals",
    "mcrs_minecraft_mob_control",
    "mcrs_mob_bench",
    "mcrs_minecraft_client_ticks",
    "mcrs_minecraft_collision_table",
    "mcrs_minecraft_command",
    "mcrs_minecraft_command_argument",
    "mcrs_minecraft_command_argument_block",
    "mcrs_minecraft_command_argument_entity",
    "mcrs_minecraft_command_argument_vanilla",
    "mcrs_minecraft_command_registry",
    "mcrs_minecraft_command_tree",
    "mcrs_minecraft_core",
    "mcrs_minecraft_attack_cooldown",
    "mcrs_minecraft_damage",
    "mcrs_minecraft_decorated_pot_pattern",
    "mcrs_minecraft_dimension",
    "mcrs_minecraft_dimension_environment",
    "mcrs_minecraft_enchantment",
    "mcrs_minecraft_entity",
    "mcrs_minecraft_entity_animation",
    "mcrs_minecraft_entity_attribute",
    "mcrs_minecraft_entity_key",
    "mcrs_minecraft_entity_model",
    "mcrs_minecraft_environment",
    "mcrs_minecraft_falling_block",
    "mcrs_minecraft_fixtures",
    "mcrs_minecraft_fog",
    "mcrs_minecraft_game_mode",
    "mcrs_minecraft_game_rule",
    "mcrs_minecraft_heightmap",
    "mcrs_minecraft_instrument",
    "mcrs_minecraft_inventory_click",
    "mcrs_minecraft_inventory_client_view",
    "mcrs_minecraft_inventory_file",
    "mcrs_minecraft_inventory_menu",
    "mcrs_minecraft_inventory_player",
    "mcrs_minecraft_inventory_transaction",
    "mcrs_minecraft_item",
    "mcrs_minecraft_item_component",
    "mcrs_minecraft_item_entity",
    "mcrs_minecraft_item_key",
    "mcrs_minecraft_item_stack",
    "mcrs_minecraft_item_table",
    "mcrs_minecraft_item_tooltip",
    "mcrs_minecraft_jukebox_song",
    "mcrs_minecraft_keys",
    "mcrs_minecraft_lang",
    "mcrs_minecraft_light_color",
    "mcrs_minecraft_light_engine",
    "mcrs_minecraft_loot",
    "mcrs_minecraft_loot_condition",
    "mcrs_minecraft_map_decoration",
    "mcrs_minecraft_mcp",
    "mcrs_minecraft_menu_geometry",
    "mcrs_minecraft_menu_key",
    "mcrs_minecraft_mesh",
    "mcrs_minecraft_model_file",
    "mcrs_minecraft_move_predict",
    "mcrs_minecraft_move_validate",
    "mcrs_minecraft_nbt",
    "mcrs_minecraft_nbt_path",
    "mcrs_minecraft_network",
    "mcrs_minecraft_noise",
    "mcrs_minecraft_pack_file",
    "mcrs_minecraft_painting_variant",
    "mcrs_minecraft_numeric",
    "mcrs_minecraft_particle",
    "mcrs_minecraft_pathfind",
    "mcrs_minecraft_physics",
    "mcrs_minecraft_pose",
    "mcrs_minecraft_potion",
    "mcrs_minecraft_probe",
    "mcrs_minecraft_predicate",
    "mcrs_minecraft_profile",
    "mcrs_minecraft_protocol",
    "mcrs_minecraft_protocol_game",
    "mcrs_minecraft_random",
    "mcrs_minecraft_recipe",
    "mcrs_minecraft_registries",
    "mcrs_minecraft_registry_catalog",
    "mcrs_minecraft_render_controller",
    "mcrs_minecraft_replication",
    "mcrs_minecraft_resource",
    "mcrs_minecraft_resource_pack",
    "mcrs_minecraft_server_settings",
    "mcrs_minecraft_simulation",
    "mcrs_minecraft_snbt",
    "mcrs_minecraft_sound",
    "mcrs_minecraft_static_registry",
    "mcrs_minecraft_swing",
    "mcrs_minecraft_text",
    "mcrs_minecraft_text_bedrock",
    "mcrs_minecraft_text_flatten",
    "mcrs_minecraft_trim",
    "mcrs_minecraft_value_provider",
    "mcrs_minecraft_volume",
    "mcrs_minecraft_wire",
    "mcrs_minecraft_wire_macros",
    "mcrs_minecraft_game_registries",
    "mcrs_minecraft_worldgen",
    "mcrs_minecraft_worldgen_builtin",
    "mcrs_minecraft_worldgen_carver",
    "mcrs_minecraft_worldgen_density",
    "mcrs_minecraft_worldgen_feature",
    "mcrs_minecraft_worldgen_feature_place",
    "mcrs_minecraft_worldgen_generator",
    "mcrs_minecraft_worldgen_structure",
    "mcrs_minecraft_worldgen_structure_place",
    "mcrs_minecraft_worldgen_surface",
    "mcrs_minecraft_worldgen_testing",
    "mcrs_molang",
    "mcrs_molang_wgsl",
    "mcrs_raknet",
    "mcrs_test_alloc",
    "mcrs_voxel",
];

const WIRE_LAYER_PACKAGES: [&str; 3] = [
    "mcrs_minecraft_protocol",
    "mcrs_minecraft_network",
    "mcrs_raknet",
];

const STANDALONE_BAKE_PACKAGES: [&str; 3] = [
    "mcrs_minecraft_model",
    "mcrs_minecraft_model_file",
    "mcrs_minecraft_item_icon",
];

const STANDALONE_BAKE_FORBIDDEN: [&str; 7] = [
    "mcrs_minecraft_network",
    "mcrs_minecraft_protocol",
    "mcrs_minecraft_client",
    "mcrs_minecraft_client_world",
    "mcrs_minecraft_server",
    "mcrs_minecraft_engine_server",
    "tokio",
];

const ENTITY_RENDER_PACKAGES: [&str; 2] = [
    "mcrs_minecraft_entity_render",
    "mcrs_minecraft_entity_visual",
];

const ENTITY_RENDER_FORBIDDEN: [&str; 7] = [
    "mcrs_minecraft_network",
    "mcrs_minecraft_protocol_game",
    "mcrs_minecraft_client",
    "mcrs_minecraft_client_entity",
    "mcrs_minecraft_client_world",
    "mcrs_minecraft_server",
    "mcrs_minecraft_engine_server",
];

const PROXY_PACKAGES: [&str; 1] = ["mcrs_minecraft_protocol_game"];

const PROXY_FORBIDDEN: [&str; 4] = [
    "mcrs_minecraft_inventory_click",
    "mcrs_minecraft_inventory_menu",
    "mcrs_minecraft_inventory_player",
    "mcrs_minecraft_inventory_transaction",
];

const CLIENT_USABLE_PACKAGES: [&str; 3] = [
    "mcrs_minecraft_engine_item",
    "mcrs_minecraft_inventory_client",
    "mcrs_minecraft_player_holders",
];

const SERVER_ONLY_PACKAGES: [&str; 4] = [
    "mcrs_minecraft_engine",
    "mcrs_minecraft_engine_server",
    "mcrs_minecraft_save",
    "mcrs_minecraft_server",
];

const INVENTORY_EDGE_PREFIXES: [&str; 5] = [
    "mcrs_minecraft_network",
    "mcrs_minecraft_protocol",
    "mcrs_minecraft_inventory_click",
    "mcrs_minecraft_inventory_client",
    "mcrs_minecraft_inventory_server",
];

const GAME_DATA_PACKAGES: [&str; 7] = [
    "mcrs_minecraft_block",
    "mcrs_minecraft_chunk",
    "mcrs_minecraft_entity",
    "mcrs_minecraft_item",
    "mcrs_minecraft_particle",
    "mcrs_minecraft_protocol_game",
    "mcrs_minecraft_registries",
];

struct Changes {
    base_ref: String,
    paths: Vec<String>,
    scope: Scope,
}

pub struct Context {
    trigger: Trigger,
    root: PathBuf,
    base_ref: String,
    head: Head,
    actions: bool,
    base: OnceCell<Result<String, String>>,
    workspace: OnceCell<Result<Workspace, String>>,
    changes: OnceCell<Result<Changes, String>>,
}

impl Context {
    pub fn new(trigger: Trigger, root: PathBuf, base_ref: String, head: Head) -> Context {
        Context {
            trigger,
            root,
            base_ref,
            head,
            actions: is_actions(std::env::var("GITHUB_ACTIONS").ok().as_deref()),
            base: OnceCell::new(),
            workspace: OnceCell::new(),
            changes: OnceCell::new(),
        }
    }

    fn workspace(&self) -> Result<&Workspace, String> {
        self.workspace
            .get_or_init(|| Workspace::load(&self.root))
            .as_ref()
            .map_err(Clone::clone)
    }

    fn base(&self) -> Result<&str, String> {
        self.base
            .get_or_init(|| {
                scope::resolve_base(&self.root, &self.base_ref, &self.head)
                    .map_err(|e| e.to_string())
            })
            .as_ref()
            .map(String::as_str)
            .map_err(Clone::clone)
    }

    fn changes(&self) -> Result<&Changes, String> {
        self.changes
            .get_or_init(|| self.compute_changes())
            .as_ref()
            .map_err(Clone::clone)
    }

    fn compute_changes(&self) -> Result<Changes, String> {
        let workspace = self.workspace()?;
        let base = self.base()?;
        let paths = scope::changed_paths(&self.root, base, &self.head)?;
        let bump = scope::touches_root_manifests(&paths)
            .then(|| scope::manifest_texts(&self.root, base, &self.head))
            .flatten()
            .and_then(|texts| scope::version_bump(workspace, &texts));
        if let Some(bump) = &bump {
            println!(
                "Cargo.toml and Cargo.lock: workspace version {} to {} only",
                bump.from, bump.to
            );
        }
        let scope = scope::scope(workspace, &paths, bump.is_some());
        Ok(Changes {
            base_ref: self.base_ref.clone(),
            paths,
            scope,
        })
    }

    fn exec(&self, program: &str, args: &[&str]) -> Result<bool, String> {
        self.exec_in(&self.root, program, args, |_| {})
    }

    fn exec_in(
        &self,
        dir: &Path,
        program: &str,
        args: &[&str],
        configure: impl FnOnce(&mut Command),
    ) -> Result<bool, String> {
        exec_in(&self.root, dir, program, args, configure)
    }
}

fn exec_in(
    root: &Path,
    dir: &Path,
    program: &str,
    args: &[&str],
    configure: impl FnOnce(&mut Command),
) -> Result<bool, String> {
    let shown = format!("{program} {}", args.join(" "));
    println!("$ {}", shown.trim_end());
    let mut command = if program.contains('/') {
        Command::new(root.join(program))
    } else {
        Command::new(program)
    };
    configure(&mut command);
    command
        .args(args)
        .current_dir(dir)
        .status()
        .map(|status| status.success())
        .map_err(|e| format!("could not run {program}: {e}; install it and put it on PATH"))
}

pub fn build_lint_driver(root: &Path) -> Outcome {
    let lints = root.join("lints");
    let channel = |dir: &Path| {
        std::fs::read_to_string(dir.join("rust-toolchain.toml"))
            .ok()
            .and_then(|text| {
                text.lines()
                    .find_map(|line| line.trim().strip_prefix("channel = ").map(str::to_owned))
            })
    };
    verdict(
        channel(root).is_some() && channel(root) == channel(&lints),
        "rust-toolchain.toml and lints/rust-toolchain.toml name different channels, so the driver would not run with the toolchain of the workspace",
        "set the same channel in both files",
    )?;
    let target = lints.join("target");
    let target = target.to_string_lossy();
    let own_toolchain = |command: &mut Command| {
        command.env_remove("RUSTUP_TOOLCHAIN");
    };
    let built = exec_in(
        root,
        &lints,
        "rustup",
        &["toolchain", "install"],
        own_toolchain,
    )? && exec_in(
        root,
        &lints,
        "cargo",
        &["build", "--release", "--locked", "--target-dir", &target],
        own_toolchain,
    )?;
    verdict(
        built,
        "the ECS lint driver does not build",
        "fix the errors above in lints/",
    )?;
    let wrapper = root.join("scripts/rustc-wrapper");
    std::fs::File::options()
        .write(true)
        .open(&wrapper)
        .and_then(|file| file.set_modified(std::time::SystemTime::now()))
        .map_err(|e| {
            format!(
                "could not touch {}: {e}; cargo and sccache keep the probes of the compiler that failed while the driver was missing",
                wrapper.display()
            )
        })?;
    Ok(String::new())
}

fn verdict(passed: bool, condition: &str, fix: &str) -> Outcome {
    if passed {
        Ok(String::new())
    } else {
        Err(format!("{condition}; {fix}"))
    }
}

const OWN_FEATURES: [&str; 2] = ["--config", "resolver.feature-unification=\"selected\""];

const WASM32_CLIENT_FEATURES: [&[&str]; 3] =
    [&[], &["--no-default-features"], &["--features", "dev"]];

fn gpu_packages(workspace: &Workspace) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = workspace
        .packages
        .iter()
        .filter(|p| {
            p.dependencies
                .iter()
                .any(|d| d.name == "wgpu" && d.kind != Kind::Dev)
        })
        .map(|p| p.name.clone())
        .collect();
    names.sort();
    names.dedup();
    if names.is_empty() {
        return Err(
            "no workspace crate depends on wgpu; add the crate that holds the GPU tests".to_owned(),
        );
    }
    Ok(names)
}

fn local_only_packages(workspace: &Workspace) -> Vec<String> {
    let mut names: Vec<String> = workspace
        .packages
        .iter()
        .filter(|p| p.dependencies.iter().any(|d| d.name == "wgpu"))
        .map(|p| p.name.clone())
        .collect();
    loop {
        let before = names.len();
        for p in &workspace.packages {
            if !names.contains(&p.name)
                && p.dependencies
                    .iter()
                    .any(|d| d.local && names.contains(&d.name))
            {
                names.push(p.name.clone());
            }
        }
        if names.len() == before {
            break;
        }
    }
    names.sort();
    names
}

impl Context {
    pub fn run(&self, check: Check) -> Outcome {
        match check {
            Check::Comments => crate::comments::check(&self.root, &self.head),
            Check::Parity => self.parity_check(),
            Check::Fmt => self.fmt(),
            Check::Keys => keys::check(
                &self.root,
                &self.head,
                &scope::changed_paths(&self.root, self.base()?, &self.head)?,
                || self.exec("cargo", &keys::GENERATE),
            ),
            Check::Clippy => self.clippy(),
            Check::EcsLint => self.ecs_lint(),
            Check::Test => self.test(),
            Check::NoBevy => self.no_bevy(),
            Check::Layers => self.layers(),
            Check::ExampleDependencies => crate::example_dependencies::check(&self.root),
            Check::CrateMap => crate::crate_map::check(&self.root),
            Check::Debt => crate::debt::check(&self.root, &self.head, self.base()?),
            Check::NoStd => self.build_for(
                "wasm32v1-none",
                &NO_STD_PACKAGES,
                "a crate that must build without std does not build for wasm32v1-none",
                "keep it #![no_std] and its dependencies free of std",
            ),
            Check::Wasm32 => self.wasm32(),
        }
    }

    fn wasm32(&self) -> Outcome {
        self.build_for(
            "wasm32-unknown-unknown",
            &WASM32_PACKAGES,
            "a crate that must run in a browser does not build for wasm32-unknown-unknown",
            "keep its dependencies free of native-only code",
        )?;
        for features in WASM32_CLIENT_FEATURES {
            let mut args = vec![
                "build",
                "--locked",
                OWN_FEATURES[0],
                OWN_FEATURES[1],
                "--target",
                "wasm32-unknown-unknown",
                "-p",
                "mcrs_minecraft_client",
                "--bin",
                "mcrs_minecraft_client",
            ];
            args.extend(features);
            verdict(
                self.exec("cargo", &args)?,
                "the client binary does not build for wasm32-unknown-unknown",
                "gate native-only code behind cfg(not(target_family = \"wasm\"))",
            )?;
        }
        Ok(String::new())
    }

    fn build_for(&self, target: &str, packages: &[&str], condition: &str, fix: &str) -> Outcome {
        let mut args = vec!["build", "--locked"];
        args.extend(OWN_FEATURES);
        args.extend(["--target", target]);
        for package in packages {
            args.extend(["-p", package]);
        }
        verdict(self.exec("cargo", &args)?, condition, fix)
    }

    fn no_bevy(&self) -> Outcome {
        let required: Vec<String> = self
            .workspace()?
            .packages
            .iter()
            .filter(|package| NO_BEVY_PACKAGES.contains(&package.name.as_str()))
            .flat_map(|package| {
                package
                    .dependencies
                    .iter()
                    .filter(|dep| dep.kind == Kind::Normal && !dep.optional)
                    .filter(|dep| dep.name.starts_with("bevy"))
                    .map(move |dep| format!("{} on {}", package.name, dep.name))
            })
            .collect();
        if !required.is_empty() {
            return Err(format!(
                "a crate below layer 4 requires Bevy ({}); make the dependency optional behind the bevy feature",
                required.join(", ")
            ));
        }
        let mut args = vec!["check", "--locked", "--no-default-features"];
        args.extend(OWN_FEATURES);
        for package in NO_BEVY_PACKAGES {
            args.extend(["-p", package]);
        }
        verdict(
            self.exec("cargo", &args)?,
            "a crate below layer 4 does not build without its default features",
            "put the code that needs Bevy behind the bevy feature",
        )
    }

    fn linked_forbidden(
        &self,
        package: &str,
        forbidden: &[&str],
        linked: &mut Vec<String>,
    ) -> Result<(), String> {
        let args = [
            "tree",
            "--locked",
            OWN_FEATURES[0],
            OWN_FEATURES[1],
            "--all-features",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--package",
            package,
        ];
        println!("$ cargo {}", args.join(" "));
        let output = Command::new("cargo")
            .args(args)
            .current_dir(&self.root)
            .output()
            .map_err(|e| format!("could not run cargo: {e}; install it and put it on PATH"))?;
        if !output.status.success() {
            return Err(format!("cargo tree failed for {package}"));
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let name = line.split_whitespace().next().unwrap_or_default();
            let found = format!("{package} links {name}");
            if forbidden.contains(&name) && !linked.contains(&found) {
                linked.push(found);
            }
        }
        Ok(())
    }

    fn layers(&self) -> Outcome {
        let mut linked = Vec::new();
        for package in WIRE_LAYER_PACKAGES {
            self.linked_forbidden(package, &GAME_DATA_PACKAGES, &mut linked)?;
        }
        if !linked.is_empty() {
            return Err(format!(
                "a crate of the wire or network layer links game data ({}); move the code that needs it to mcrs_minecraft_protocol_game or above",
                linked.join(", ")
            ));
        }
        for package in STANDALONE_BAKE_PACKAGES {
            self.linked_forbidden(package, &STANDALONE_BAKE_FORBIDDEN, &mut linked)?;
        }
        if !linked.is_empty() {
            return Err(format!(
                "a model bake links the network, a client or a server ({}); a viewer bakes from the pack alone",
                linked.join(", ")
            ));
        }
        for package in PROXY_PACKAGES {
            self.linked_forbidden(package, &PROXY_FORBIDDEN, &mut linked)?;
        }
        if !linked.is_empty() {
            return Err(format!(
                "the play-state packets link an inventory layout or rules crate ({}); a proxy takes the packets alone, so move the key or value they need to a key or data crate",
                linked.join(", ")
            ));
        }
        let edge: Vec<String> = self
            .workspace()?
            .packages
            .iter()
            .filter(|package| package.name == "mcrs_minecraft_vanilla_inventory")
            .flat_map(|package| {
                package
                    .dependencies
                    .iter()
                    .filter(|dep| dep.kind == Kind::Normal)
                    .filter(|dep| {
                        INVENTORY_EDGE_PREFIXES
                            .iter()
                            .any(|prefix| dep.name.starts_with(prefix))
                    })
                    .map(move |dep| format!("{} on {}", package.name, dep.name))
            })
            .collect();
        if !edge.is_empty() {
            return Err(format!(
                "the inventory gameplay depends on the packet edge ({}); move the code that needs it to mcrs_minecraft_inventory_server",
                edge.join(", ")
            ));
        }
        for package in CLIENT_USABLE_PACKAGES {
            self.linked_forbidden(package, &SERVER_ONLY_PACKAGES, &mut linked)?;
        }
        if !linked.is_empty() {
            return Err(format!(
                "an inventory crate that a client uses links a server-only crate ({}); move the code that needs it to mcrs_minecraft_vanilla_inventory",
                linked.join(", ")
            ));
        }
        for package in ENTITY_RENDER_PACKAGES {
            self.linked_forbidden(package, &ENTITY_RENDER_FORBIDDEN, &mut linked)?;
        }
        if linked.is_empty() {
            Ok(String::new())
        } else {
            Err(format!(
                "an entity renderer crate links the network, the play-state packets, a client or a server ({}); a viewer draws an entity with no connection",
                linked.join(", ")
            ))
        }
    }

    fn parity_check(&self) -> Outcome {
        let base = self.base()?;
        let changed = scope::changed_paths(&self.root, base, &self.head)?;
        let selection = if self.trigger == Trigger::Commit {
            parity::Selection::Changed(&changed)
        } else {
            parity::Selection::Every
        };
        let annotate = self.actions.then_some(changed.as_slice());
        parity::check(&self.root, base, &self.head, selection, annotate)
    }

    fn fmt(&self) -> Outcome {
        const CONDITION: &str = "files need formatting";
        const FIX: &str = "run cargo fmt --all";
        if !matches!(self.trigger, Trigger::Edit | Trigger::Commit) {
            return verdict(
                self.exec("cargo", &["fmt", "--all", "--check"])?,
                CONDITION,
                FIX,
            );
        }
        let workspace = self.workspace()?;
        let staged = self.trigger == Trigger::Commit;
        let (paths, base_ref) = if staged {
            (
                scope::staged_paths(&self.root, self.base()?)?,
                self.base_ref.as_str(),
            )
        } else {
            let changes = self.changes()?;
            (changes.paths.clone(), changes.base_ref.as_str())
        };
        let mut by_edition: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for path in paths
            .iter()
            .filter(|p| p.ends_with(".rs") && (staged || self.root.join(p).exists()))
        {
            let owner = workspace
                .owner(path)
                .or_else(|| workspace.root_package())
                .ok_or_else(|| format!("no package owns {path}; add it to a workspace crate"))?;
            by_edition
                .entry(owner.edition.as_str())
                .or_default()
                .push(path);
        }
        if by_edition.is_empty() {
            println!("no Rust file changed since {base_ref}");
            return Ok(String::new());
        }
        let mut passed = true;
        for (edition, files) in by_edition {
            if staged {
                for file in files {
                    passed &= self.rustfmt_index(edition, file)?;
                }
                continue;
            }
            let mut args = vec![
                "--check",
                "--edition",
                edition,
                "--config",
                "skip_children=true",
            ];
            args.extend(files);
            passed &= self.exec("rustfmt", &args)?;
        }
        verdict(passed, CONDITION, FIX)
    }

    fn rustfmt_index(&self, edition: &str, path: &str) -> Result<bool, String> {
        let blob = crate::git::run(&self.root, &["show", &format!(":{path}")])
            .map_err(|e| e.to_string())?;
        println!("$ rustfmt --edition {edition} < :{path}");
        let mut child = Command::new("rustfmt")
            .args(["--edition", edition, "--config", "skip_children=true"])
            .current_dir(&self.root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("could not run rustfmt: {e}; install it and put it on PATH"))?;
        let mut stdin = child.stdin.take().ok_or("rustfmt has no standard input")?;
        stdin
            .write_all(&blob)
            .map_err(|e| format!("could not pass {path} to rustfmt: {e}"))?;
        drop(stdin);
        let formatted = child
            .wait_with_output()
            .map_err(|e| format!("could not wait for rustfmt: {e}"))?;
        let clean = formatted.status.success() && formatted.stdout == blob;
        if !clean {
            println!("{path}: the staged contents are not formatted");
        }
        Ok(clean)
    }

    fn clippy(&self) -> Outcome {
        let mut args = vec!["clippy", "--workspace"];
        args.extend(["--all-targets", "--locked", "--", "-D", "warnings"]);
        verdict(
            self.exec("cargo", &args)?,
            "clippy reported diagnostics",
            "resolve the diagnostics above",
        )?;
        verdict(
            self.exec(
                "cargo",
                &[
                    "clippy",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--features",
                    "mcrs_minecraft_client/dev",
                    "--",
                    "-D",
                    "warnings",
                ],
            )?,
            "clippy reported diagnostics for the client with its dev feature",
            "resolve the diagnostics above",
        )
    }

    fn ecs_lint(&self) -> Outcome {
        let lints = self.root.join("lints");
        let own_toolchain = |command: &mut Command| {
            command.env_remove("RUSTUP_TOOLCHAIN");
        };
        verdict(
            self.exec_in(
                &lints.join("fixture"),
                "cargo",
                &[
                    "check",
                    "--all-targets",
                    "--locked",
                    "--config",
                    "build.warnings=\"deny\"",
                ],
                own_toolchain,
            )?,
            "lints/fixture has a missing or an extra ECS lint",
            "make the lints of the driver match the expectations of the fixture",
        )?;
        verdict(
            self.exec_in(
                &self.root,
                "cargo",
                &[
                    "check",
                    "--workspace",
                    "--all-targets",
                    "--locked",
                    "--config",
                    "build.warnings=\"deny\"",
                ],
                |command| {
                    command.env(
                        "RUSTC_WORKSPACE_WRAPPER",
                        lints.join("target/release/mcrs-lint-driver"),
                    );
                },
            )?,
            "the ECS lints or rustc reported diagnostics",
            "fix the code, or add an expectation with a reason as docs/ecs-lint.md describes",
        )
    }

    fn test(&self) -> Outcome {
        let (profile, selection) = match self.trigger {
            Trigger::Full => ("full", Scope::Workspace),
            Trigger::Gpu => ("gpu", Scope::Packages(gpu_packages(self.workspace()?)?)),
            _ => {
                let changes = self.changes()?;
                let selection = changes.scope.clone().with_dependents(self.workspace()?);
                if selection == Scope::Packages(Vec::new()) {
                    println!(
                        "no crate changed since {}; nothing to test",
                        changes.base_ref
                    );
                    return Ok(String::new());
                }
                let hosted =
                    std::env::var_os("RUNNER_ENVIRONMENT").is_some_and(|v| v == "github-hosted");
                (if hosted { "ci-hosted" } else { "ci" }, selection)
            }
        };
        let local_only = if std::env::var_os("CI").is_some() && self.trigger != Trigger::Gpu {
            local_only_packages(self.workspace()?)
        } else {
            Vec::new()
        };
        let mut args = vec!["nextest", "run", "--profile", profile, "--locked"];
        match &selection {
            Scope::Workspace => {
                args.push("--workspace");
                for name in &local_only {
                    args.extend(["--exclude", name.as_str()]);
                }
            }
            Scope::Packages(names) => {
                let kept: Vec<&String> = names.iter().filter(|n| !local_only.contains(n)).collect();
                if kept.is_empty() {
                    println!("only crates that are tested locally changed; nothing to test here");
                    return Ok(String::new());
                }
                for name in kept {
                    args.extend(["-p", name.as_str()]);
                }
            }
        }
        let passed = self.exec("cargo", &args)?;
        let core_selected = match &selection {
            Scope::Workspace => true,
            Scope::Packages(names) => names.iter().any(|n| {
                n == "mcrs_minecraft_core" || n == "mcrs_minecraft_resource" || n == "mcrs_voxel"
            }),
        };
        if !passed || self.trigger == Trigger::Gpu || !core_selected {
            return verdict(
                passed,
                "a test failed, or the selection ran no test",
                "fix the failing tests above; a crate with no default-tier test needs one",
            );
        }
        verdict(
            self.exec(
                "cargo",
                &[
                    "test",
                    "--doc",
                    "--locked",
                    "-p",
                    "mcrs_minecraft_core",
                    "-p",
                    "mcrs_minecraft_resource",
                    "-p",
                    "mcrs_voxel",
                ],
            )?,
            "a core, resource or voxel doctest failed",
            "fix the doctests above",
        )
    }
}

pub fn root_of(start: &Path) -> Result<PathBuf, String> {
    let top = crate::git::text(start, &["rev-parse", "--show-toplevel"])
        .map_err(|e| format!("{e}; run this from inside the repository"))?;
    Ok(PathBuf::from(top.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metadata::Package;
    use crate::scope::tests::Repo;

    fn context(repo: &Repo, trigger: Trigger) -> Context {
        let ctx = Context::new(trigger, repo.0.clone(), "base".to_owned(), Head::Worktree);
        let workspace = Workspace {
            packages: vec![Package {
                name: "x".to_owned(),
                dir: "crates/x".to_owned(),
                edition: "2024".to_owned(),
                description: None,
                dependencies: Vec::new(),
            }],
        };
        ctx.workspace.set(Ok(workspace)).unwrap();
        ctx
    }

    #[test]
    fn only_the_value_true_means_a_run_under_actions() {
        let rows = [
            (Some("true"), true),
            (Some("false"), false),
            (Some("True"), false),
            (Some(""), false),
            (None, false),
        ];
        for (value, expected) in rows {
            assert_eq!(is_actions(value), expected, "{value:?}");
        }
    }

    #[test]
    fn parity_judges_the_changed_files_locally_and_every_file_elsewhere() {
        let claim = "#[test]\nfn vanilla_value() {\n    assert_eq!(got(), 1);\n}\n";
        let repo = Repo::new("parity-selection");
        repo.init();
        repo.write("crates/x/src/old.rs", claim);
        repo.commit("base");
        repo.git(&["branch", "base"]);
        repo.write("crates/x/src/new.rs", claim);
        let detail = |trigger| context(&repo, trigger).run(Check::Parity);
        let one = Ok("1 files; 1 vanilla claims outside parity files".to_owned());
        let both = Ok("2 files; 2 vanilla claims outside parity files".to_owned());
        assert_eq!(detail(Trigger::Commit), one);
        assert_eq!(detail(Trigger::Lint), both);
    }

    #[test]
    fn the_commit_trigger_formats_what_is_staged_and_nothing_else() {
        let repo = Repo::new("fmt-staged");
        repo.init();
        repo.write("crates/x/src/lib.rs", "fn a() {}\n");
        repo.commit("base");
        repo.git(&["branch", "base"]);
        let formats = |trigger| context(&repo, trigger).run(Check::Fmt).is_ok();
        let draft = "crates/x/src/draft.rs";

        repo.write(draft, "fn   b( ){ }\n");
        assert!(formats(Trigger::Commit), "an untracked file was checked");
        assert!(!formats(Trigger::Edit));

        repo.git(&["add", draft]);
        repo.write(draft, "fn b() {}\n");
        assert!(
            !formats(Trigger::Commit),
            "the worktree copy was checked instead of the staged one"
        );

        repo.git(&["add", draft]);
        repo.write(draft, "fn   b( ){ }\n");
        assert!(
            formats(Trigger::Commit),
            "an unstaged edit was checked instead of the staged copy"
        );
    }
}
