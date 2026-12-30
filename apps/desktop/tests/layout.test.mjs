import assert from "node:assert/strict";
import { test } from "node:test";
import { buildFlowGraph } from "../src/lib/layout.ts";
import { inspectorNode, summarizeTargets } from "../src/lib/agentState.ts";
import { useActionDialog } from "../src/lib/actionDialog.ts";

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

function checkPreserved(saved, flow) {
  const nodes = checkFlow(flow);
  for (const [id, position] of Object.entries(saved)) {
    assert.deepEqual(nodes[id], position, id + " moved");
  }
  return nodes;
}

test("refresh with a partial layout keeps the six agent connections pointing right", () => {
  const initial = checkFlow(buildFlowGraph(graph, {}, view));
  delete initial["pkg:icydog"];
  delete initial["cfg:icydog"];
  const flow = buildFlowGraph(graph, { nodes: initial }, { ...view, x: -750 });
  assert.ok(flow.arranged);
  checkPreserved(initial, flow);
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

test("creating a config or project from the source's context menu never covers the source", () => {
  const saved = checkFlow(buildFlowGraph(graph, {}, view, null, true));
  saved["pkg:icydog"].x -= 80;
  for (const [kind, from, to] of [
    ["config", "pkg:taste", "cfg:new"],
    ["agent", "cfg:taste", "agent:new"],
  ]) {
    const next = structuredClone(graph);
    next[kind + "s"].push({ id: to, enabled: true });
    next.edges.push({ id: from + "-" + to, source: from, target: to, kind: kind === "config" ? "select" : "apply" });
    const anchor = { kind, x: saved[from].x + 110, y: saved[from].y + 35 };
    const added = buildFlowGraph(next, { nodes: saved }, view, anchor);
    const nodes = checkPreserved(saved, added);
    assert.equal(added.arranged, true);
    assert.equal(buildFlowGraph(next, { nodes }, view).arranged, false);
  }
});

test("dropping a new node preserves a free position and rejects backwards edges", () => {
  const saved = checkFlow(buildFlowGraph(graph, {}, view, null, true));
  saved["pkg:icydog"].x -= 30;
  const next = structuredClone(graph);
  next.agents.push({ id: "agent:new" });
  next.edges.push({ id: "new", source: "cfg:taste", target: "agent:new", kind: "apply" });
  const anchor = { kind: "agent", x: 1512, y: 1500 };
  const placed = buildFlowGraph(next, { nodes: saved }, view, anchor);
  assert.equal(placed.arranged, false);
  const nodes = checkFlow(placed);
  assert.deepEqual(nodes["pkg:icydog"], saved["pkg:icydog"]);
  assert.deepEqual(nodes["agent:new"], { x: 1400, y: 1461 });
  const backwards = buildFlowGraph(next, { nodes: saved }, view, { ...anchor, x: -400 });
  checkPreserved(saved, backwards);
  assert.equal(backwards.arranged, true);
});

test("import, configure, bind, unbind and remove leave existing hand-tuned coordinates intact", () => {
  const initial = checkFlow(buildFlowGraph(graph, {}, view));
  initial["pkg:icydog"].x -= 45;
  initial["agent:codex"].x += 101;
  let saved = structuredClone(initial);
  const next = structuredClone(graph);
  function update(anchor = null) {
    const result = buildFlowGraph(next, { nodes: saved }, view, anchor);
    saved = checkPreserved(initial, result);
  }
  next.packages.push({ id: "pkg:new" });
  update({ kind: "package", x: 2500, y: 600 });
  const pkg = saved["pkg:new"];
  next.configs.push({ id: "cfg:new", enabled: true });
  next.edges.push({ id: "select", source: "pkg:new", target: "cfg:new", kind: "select" });
  update({ kind: "config", x: pkg.x + 110, y: pkg.y + 42 });
  assert.deepEqual(saved["pkg:new"], pkg);
  const withConfig = structuredClone(saved);
  next.edges.push({ id: "binding", source: "cfg:new", target: "agent:codex", kind: "apply" });
  update();
  assert.deepEqual(saved, withConfig);
  next.edges.pop();
  update();
  next.edges.pop();
  next.configs.pop();
  update();
  next.packages.pop();
  update();
  assert.deepEqual(saved, initial);
});

test("batch additions fill free space around saved columns, even after panning", () => {
  const initial = checkFlow(buildFlowGraph(graph, {}, view, null, true));
  for (const p of Object.values(initial)) { p.x -= 3000; p.y += 1234; }
  const next = structuredClone(graph);
  for (const i of [1, 2, 3]) {
    next.packages.push({ id: "pkg:" + i });
    next.configs.push({ id: "cfg:" + i, enabled: true });
    next.agents.push({ id: "agent:" + i });
    next.edges.push({ id: "s" + i, source: "pkg:" + i, target: "cfg:" + i, kind: "select" });
    next.edges.push({ id: "a" + i, source: "cfg:" + i, target: "agent:" + i, kind: "apply" });
  }
  const result = buildFlowGraph(next, { nodes: initial }, view);
  const saved = checkPreserved(initial, result);
  assert.equal(saved["pkg:1"].x, initial["pkg:taste"].x);
  assert.equal(saved["cfg:2"].x, initial["cfg:taste"].x);
  assert.equal(saved["agent:3"].x, initial["agent:codex"].x);
  assert.deepEqual(checkFlow(buildFlowGraph(graph, { nodes: saved }, view)), initial);
});

test("unbound agents and intentionally disabled configurations do not count as errors", () => {
  const agents = [{ status: "empty", configs: [] }, { status: "empty", configs: ["paused"] }];
  assert.deepEqual(summarizeTargets(agents), { pending: 0, unresolved: 0 });
  agents.push({ status: "ok" }, { status: "pending" });
  assert.deepEqual(summarizeTargets(agents), { pending: 1, unresolved: 0 });
  agents.push({ status: "missing" }, { status: "drifted" }, { status: "conflict" });
  assert.deepEqual(summarizeTargets(agents), { pending: 1, unresolved: 3 });
});

test("an agent selected from the tray can be inspected before the first package exists", () => {
  const empty = { packages: [], agents: graph.agents };
  const agent = empty.agents[2];
  assert.deepEqual(inspectorNode(empty, [], agent.id).data, { kind: "agent", item: agent });
  assert.equal(inspectorNode(empty, [], "agent:removed"), null);
  const { nodes } = buildFlowGraph(graph, {}, view);
  assert.equal(inspectorNode(graph, nodes, agent.id), nodes.find((node) => node.id === agent.id));
});

test("a canvas dialog blocks dismissal and duplicate writes until the result arrives", async () => {
  const dialog = useActionDialog();
  dialog.open.value = true;
  let finish;
  const first = dialog.submit(() => new Promise((resolve) => { finish = resolve; }));
  dialog.open.value = false;
  assert.equal(dialog.open.value, true);
  await dialog.submit(() => assert.fail("submitted twice"));
  assert.equal(dialog.pending.value, true);
  finish(true);
  await first;
  assert.equal(dialog.open.value, false);
  assert.equal(dialog.pending.value, false);
  await dialog.submit(() => assert.fail("submitted after closing"));
});

test("a failed canvas action can be corrected and submitted again", async () => {
  const dialog = useActionDialog();
  dialog.open.value = true;
  await dialog.submit(async () => false);
  assert.equal(dialog.open.value, true);
  assert.equal(dialog.pending.value, false);
  await dialog.submit(async () => true);
  assert.equal(dialog.open.value, false);
});
