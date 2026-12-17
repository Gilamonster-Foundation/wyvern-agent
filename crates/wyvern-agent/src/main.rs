// Copyright 2026 The Wyvern Authors
//
// Licensed under either of
//
//   * Apache License, Version 2.0 (LICENSE-APACHE or
//     https://www.apache.org/licenses/LICENSE-2.0)
//   * MIT license (LICENSE-MIT or https://opensource.org/licenses/MIT)
//
// at your option.

//! Thin headless entrypoint for the wyvern orchestration daemon.
//!
//! This binary is deliberately minimal: the daemon's whole job is to
//! mount the [`DragonRider`](wyvern_agent::DragonRider) on its seams
//! (dispatcher, hangar, grader) and fly a [`Flight`]. There is no UI and
//! no model awareness here. The scaffold wires the deterministic stubs
//! and flies a tiny demonstration flight so `cargo run` shows the engine
//! end-to-end; the real daemon swaps in the agent-mesh dispatcher, the
//! bare-git hangar, and the arbiter-quorum grader behind the same seams.

use wyvern_agent::{DragonRider, ScriptedGrader, ToolSource};
use wyvern_dispatch::StubDispatcher;
use wyvern_flight::{Flight, Outcome, Phase};
use wyvern_hangar::InMemoryHangar;
use wyvern_tools::{McpBridge, Mode, ScriptedTool, ToolRegistry};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // --yolo (ADR-0004): the core four run with NO path checks; the
    // container (OpenShell or equivalent) is the boundary. Without the
    // flag the agent runs in Confined mode — lexical hygiene only,
    // explicitly not a security boundary.
    let yolo = std::env::args().any(|a| a == "--yolo");
    let mode = if yolo {
        println!("[wyvern] --yolo: no sandbox; containment is the container's job");
        Mode::yolo()
    } else {
        Mode::confined(std::env::temp_dir().join("wyvern-agent-demo"))
    };

    let flight = Flight::new(vec![
        Phase::new("scaffold the engine", 3),
        Phase::new("debrief the calibration log", 3),
    ])?;

    let dispatcher = StubDispatcher::new();
    let mut hangar = InMemoryHangar::new();
    let grader = ScriptedGrader::new([Outcome::Pass, Outcome::Pass]);

    let mut rider = DragonRider::new(&dispatcher, &mut hangar, &grader);
    let report = rider.fly(&flight).await?;

    println!("[wyvern] flight terminated: {:?}", report.state.status());
    println!("[wyvern] calibration log:");
    println!("{}", report.log.to_ndjson());

    // Mount the barest tool surface (ADR-0003) in the chosen posture
    // (ADR-0004): the core four plus one MCP-bridged capability,
    // reached through the ToolSource seam.
    if let Some(root) = mode.root() {
        std::fs::create_dir_all(root)?;
    }
    let mut registry = ToolRegistry::new();
    registry.mount_barest(mode)?;
    let mut bridge = McpBridge::new();
    let weather_tool = ScriptedTool::new(
        "weather",
        serde_json::json!({
            "type": "object",
            "properties": {"city": {"type": "string"}},
            "required": ["city"]
        }),
        "sunny, 21c",
    )?;
    bridge.script(weather_tool)?;
    bridge.mount(&mut registry)?;

    // Drive everything through the ToolSource seam: the worker loop
    // sees a flat listing and invokes by name, never knowing which
    // tools are core and which are bridged.
    let tools: &dyn ToolSource = &registry;
    println!("[wyvern] mounted tools:");
    for (name, _) in tools.listing() {
        println!("[wyvern]   - {name}");
    }

    // One core tool: write a briefing file, then read it back.
    tools
        .invoke(
            "write",
            serde_json::json!({"path": "briefing.txt", "content": "sorties: 2\n"}),
        )
        .await?;
    let read = tools
        .invoke("read", serde_json::json!({"path": "briefing.txt"}))
        .await?;
    println!("[wyvern] read back briefing: {}", read.output.trim());

    // One MCP-bridged tool: indistinguishable from a core tool here.
    let weather = tools
        .invoke("weather", serde_json::json!({"city": "Reykjavik"}))
        .await?;
    println!("[wyvern] weather (via MCP bridge): {}", weather.output);

    Ok(())
}
