//! Both commands read the same map before they write anything.

use greycard_core::merge::testing::write_dng;
use greycard_engine::testing::scratch_dir;
use std::process::Command;

#[test]
fn defect_map_is_checked_by_both_commands() {
    let dir = scratch_dir("cli-defect-map");
    let raw = dir.join("test.dng");
    write_dng(&raw, vec![1000; 128 * 96], 128, 96, (1, 60), "Test Cam");
    let map = dir.join("map.json");
    let valid = r#"{"model":"Test Cam","body_serial":"001","raw_width":128,"raw_height":96,"pixels":[[8,9]]}"#;
    for command in ["develop", "export"] {
        let mut run = Command::new(env!("CARGO_BIN_EXE_greycard"));
        run.arg(command)
            .arg("--defect-map")
            .arg(&map)
            .arg(&raw)
            .env("XDG_CONFIG_HOME", dir.join("config"))
            .env("XDG_DATA_HOME", dir.join("data"))
            .env("XDG_CACHE_HOME", dir.join("cache"))
            .env("XDG_STATE_HOME", dir.join("state"));
        let output = if command == "develop" {
            run.args(["--no-hot-pixels", "--dng"]);
            dir.join("result.dng")
        } else {
            run.args(["--cpu", "--no-sidecars"]);
            dir.join("result.png")
        };
        run.arg(&output);
        std::fs::write(&map, valid.replace("[8,9]", "[128,9]")).unwrap();
        let rejected = run.output().unwrap();
        let why = String::from_utf8_lossy(&rejected.stderr);
        assert!(
            !rejected.status.success() && why.contains("invalid full RAW coordinate"),
            "{command}: {why}"
        );
        assert!(!output.exists());

        // No EXIF body serial in the synthetic camera. The frame still renders.
        std::fs::write(&map, valid).unwrap();
        let skipped = run.env("RUST_LOG", "warn").output().unwrap();
        let why = String::from_utf8_lossy(&skipped.stderr);
        assert!(
            skipped.status.success() && why.contains("missing body serial"),
            "{command}: {why}"
        );
        assert!(output.is_file());
    }
}
