//! Regression test ensuring adaptive Dark-pole contrast failures are reflected
//! consistently in the accessibility audit contrast summary.

#![cfg(not(target_arch = "wasm32"))]

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[test]
fn adaptive_dark_contrast_failure_is_reflected_in_contrast_summary() {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("lumina-builder-a11y-probe-{nanos}"));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    let project_path = dir.join("adaptive_contrast.lumina");

    let json = r##"{
  "metadata": { "name": "AdaptiveContrastGap" },
  "app_theme": "frosted",
  "appearance_mode": "adaptive",
  "screens": [
    {
      "id": "s1",
      "name": "Main",
      "width": 800,
      "height": 600,
      "is_start": true,
      "root": {
        "id": "root",
        "widget": { "type": "VStack" },
        "children": [
          {
            "id": "lbl1",
            "widget": { "type": "Label", "text": "Dark-mode invisible label" },
            "style": { "text_color": "#1E1E22" }
          }
        ]
      }
    }
  ]
}"##;
    std::fs::write(&project_path, json).expect("write .lumina fixture");

    let output = Command::new(env!("CARGO_BIN_EXE_lumina-builder"))
        .args([
            "audit",
            project_path.to_str().expect("utf8 path"),
            "--format",
            "json",
        ])
        .output()
        .expect("run lumina-builder audit");

    let _ = std::fs::remove_dir_all(&dir);

    assert!(
        matches!(output.status.code(), Some(0) | Some(1)),
        "audit CLI failed unexpectedly (status={:?}): {}",
        output.status.code(),
        String::from_utf8_lossy(&output.stderr)
    );

    let report: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("parse audit JSON");
    let widgets = report["widgets"].as_array().expect("widgets array");
    let lbl = widgets
        .iter()
        .find(|w| w["node_id"] == "lbl1")
        .expect("lbl1 entry");

    assert_eq!(lbl["status"], "fail");
    let passes_aa = lbl["contrast"]["passes_aa"].as_bool().expect("passes_aa");
    let ratio = lbl["contrast"]["normal_ratio"]
        .as_f64()
        .expect("normal_ratio");
    assert!(
        !passes_aa && ratio < 4.5,
        "adaptive Dark-pole AA contrast failure must not report Light-only passing contrast summary (passes_aa={passes_aa}, ratio={ratio:.2})"
    );
}
