import assert from "node:assert/strict";
import { test } from "node:test";
import { buildFlowGraph } from "../src/lib/layout.ts";

const view = { x: -178, y: 90, zoom: 0.73, width: 1600, height: 930 };
const graph = {
  packages: ["node_repl", "impeccable", "taste", "icydog"].map((name) => ({ id: "pkg:" + name })),
  configs: ["node_repl", "impeccable", "taste", "icydog"].map((name) => ({ id: "cfg:" + name, enabled: true })),
  agents: ["agy", "claude", "codex", "gemini", "kimi", "zcode"].map((name) => ({ id: "agent:" + name })),
  edges: [],
};
function connect(source, target, kind) {
  graph.edges.push({ id: source + "-" + target, source, target, kind });
}
for (const pkg of graph.packages) connect(pkg.id, pkg.id.replace("pkg:", "cfg:"), "select");
for (const agent of graph.agents) connect("cfg:icydog", agent.id, "apply");
connect("cfg:node_repl", "agent:codex", "apply");
connect("cfg:taste", "agent:zcode", "apply");
connect("cfg:impeccable", "agent:zcode", "apply");

function checkFlow(flow) {
  const positions = Object.fromEntries(flow.nodes.map((n) => [n.id, n.position]));
  for (const { source, target } of flow.edges) {
    assert.ok(positions[source].x + 236 < positions[target].x, source + " -> " + target);
  }
  for (const a of flow.nodes) {
    for (const b of flow.nodes) {
      if (a.id === b.id) continue;
      assert.ok(Math.abs(a.position.x - b.position.x) >= 236 ||
        Math.abs(a.position.y - b.position.y) >= 90, a.id + " overlaps " + b.id);
    }
  }
  return positions;
}

test("refresh with a partial layout keeps the six agent connections pointing right", () => {
  const initial = checkFlow(buildFlowGraph(graph, {}, view));
  delete initial["pkg:icydog"];
  delete initial["cfg:icydog"];
  const flow = buildFlowGraph(graph, { nodes: initial }, { ...view, x: -750 });
  assert.ok(flow.arranged);
  checkFlow(flow);
  assert.equal(flow.edges.length, graph.edges.length);
});

test("a saved reversed chain or overlapping nodes are repaired even on first load", () => {
  for (const patch of [
    { "cfg:icydog": { x: 1260, y: 310 } },
    { "cfg:icydog": { x: 505, y: 310 }, "cfg:taste": { x: 505, y: 320 } },
  ]) {
    const saved = checkFlow(buildFlowGraph(graph, {}, view, null, true));
    const flow = buildFlowGraph(graph, { nodes: { ...saved, ...patch } }, view);
    assert.ok(flow.arranged);
    const nodes = checkFlow(flow);
    assert.equal(buildFlowGraph(graph, { nodes }, view).arranged, false);
  }
});

test("a valid hand-adjusted position survives refresh and disabled edges keep their endpoints", () => {
  const saved = checkFlow(buildFlowGraph(graph, {}, view, null, true));
  saved["pkg:icydog"].x -= 42;
  const disabled = structuredClone(graph);
  disabled.configs.find((c) => c.id === "cfg:icydog").enabled = false;
  const flow = buildFlowGraph(disabled, { nodes: saved }, view);
  assert.equal(flow.arranged, false);
  assert.deepEqual(checkFlow(flow), saved);
  const outgoing = flow.edges.filter((e) => e.source === "cfg:icydog");
  assert.equal(outgoing.length, 6);
  assert.ok(outgoing.every((e) => e.style.strokeDasharray !== "0"));
});

test("short chains, empty agents and packages stay in the correct lanes", () => {
  const detached = structuredClone(graph);
  detached.edges = detached.edges.filter((e) => e.kind === "select" || e.target === "agent:codex");
  detached.packages.push({ id: "pkg:unbound" });
  const flow = buildFlowGraph(detached, {}, view);
  checkFlow(flow);
  for (const type of ["package", "config", "agent"]) {
    const lane = flow.nodes.filter((n) => n.type === type);
    assert.equal(new Set(lane.map((n) => n.position.x)).size, 1);
  }
});
