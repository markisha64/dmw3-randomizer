//! End-to-end ROM build check.
//!
//! This test is ignored by default because it needs real game ROMs. Point the
//! `ROM_PAL`, `ROM_NTSCUS` and `ROM_NTSCJP` environment variables at the ROM
//! files and run it explicitly:
//!
//! ```shell
//! ROM_PAL=/path/to/pal.bin ROM_NTSCUS=/path/to/usa.bin \
//!     cargo test --release --test roms -- --ignored --nocapture
//! ```
//!
//! `ROM_SEEDS` selects the seeds to try (comma or whitespace separated,
//! defaults to `1,2,3`) and `ROM_PRESET` optionally points at a preset JSON.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

struct Rom {
    version: &'static str,
    env: &'static str,
}

const ROMS: &[Rom] = &[
    Rom {
        version: "PAL",
        env: "ROM_PAL",
    },
    Rom {
        version: "NTSCU",
        env: "ROM_NTSCUS",
    },
    Rom {
        version: "NTSCJ",
        env: "ROM_NTSCJP",
    },
];

fn seeds() -> Vec<u64> {
    let raw = env::var("ROM_SEEDS").unwrap_or_else(|_| String::from("1,2,3"));

    let seeds: Vec<u64> = raw
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<u64>()
                .unwrap_or_else(|_| panic!("invalid seed {part:?} in ROM_SEEDS={raw:?}"))
        })
        .collect();

    assert!(!seeds.is_empty(), "ROM_SEEDS did not contain any seeds");
    seeds
}

fn env_path(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn output_dir(rom: &Path, seed: u64) -> PathBuf {
    let rom_name = rom
        .file_name()
        .unwrap_or_else(|| panic!("ROM path {} has no file name", rom.display()));

    Path::new("randomized")
        .join(rom_name)
        .join(seed.to_string())
}

#[test]
#[ignore = "needs real ROMs; set ROM_PAL, ROM_NTSCUS and/or ROM_NTSCJP"]
fn builds_every_provided_rom_for_every_seed() {
    let randomizer = env!("CARGO_BIN_EXE_dmw3_randomizer");
    let preset = env_path("ROM_PRESET");
    let seeds = seeds();

    let mut tested = 0;

    for rom in ROMS {
        let Some(path) = env_path(rom.env) else {
            eprintln!("skip {}: {} is not set", rom.version, rom.env);
            continue;
        };

        assert!(
            path.is_file(),
            "{} points at {}, which is not a file",
            rom.env,
            path.display()
        );

        for &seed in &seeds {
            let dir = output_dir(&path, seed);

            // Remove previous output so a failed build cannot pass on stale files.
            match fs::remove_dir_all(&dir) {
                Ok(()) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => panic!("failed to clean {}: {err}", dir.display()),
            }

            eprintln!(
                "building {} seed {seed} from {}",
                rom.version,
                path.display()
            );

            let mut command = Command::new(randomizer);
            command.arg(&path).arg("--seed").arg(seed.to_string());
            if let Some(preset) = &preset {
                command.arg("--preset").arg(preset);
            }

            let output = command
                .output()
                .unwrap_or_else(|err| panic!("failed to start {randomizer}: {err}"));

            if !output.status.success() {
                panic!(
                    "{} seed {seed} failed with {}\n--- stdout ---\n{}\n--- stderr ---\n{}",
                    rom.version,
                    output.status,
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr),
                );
            }

            for extension in ["bin", "cue"] {
                let artifact = dir.join(format!("new.{extension}"));
                let size = fs::metadata(&artifact)
                    .unwrap_or_else(|err| {
                        panic!(
                            "{} seed {seed} did not produce {}: {err}",
                            rom.version,
                            artifact.display()
                        )
                    })
                    .len();

                assert!(
                    size > 0,
                    "{} seed {seed} produced an empty {}",
                    rom.version,
                    artifact.display()
                );
            }

            eprintln!("ok {} seed {seed} -> {}", rom.version, dir.display());
            tested += 1;
        }
    }

    assert!(
        tested > 0,
        "no ROMs tested; set ROM_PAL, ROM_NTSCUS and/or ROM_NTSCJP"
    );
}
