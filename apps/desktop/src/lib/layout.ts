import dagre from "@dagrejs/dagre";
import { MarkerType, type Edge, type Node } from "@xyflow/vue";
import type { GraphSnapshot, LayoutData } from "@/api";

const NODE_SEP = 56;
const COLUMN_GAP = 240;
const EDGE_GAP = 16;

const SIZES: Record<string, { width: number; height: number }> = {
  package: { width: 224, height: 90 },
  config: { width: 236, height: 78 },
  agent: { width: 224, height: 78 },
};

// Dagre can put a short chain in a different rank than other nodes of
// the same kind. Use its vertical ordering, but keep the three lanes fixed.
const COLUMN_X: Record<string, number> = {
  package: 40,
  config: 40 + SIZES.package.width + COLUMN_GAP,
  agent: 40 + SIZES.package.width + SIZES.config.width + COLUMN_GAP * 2 + 80,
};

type Point = { x: number; y: number };

function needsArrangement(
  nodes: Node[],
  edges: GraphSnapshot["edges"],
  saved: Record<string, Point>,
) {
  // Missing positions are new nodes. Only validate positions we actually have.
  const rects = new Map<string, { left: number; top: number; right: number; bottom: number }>();
  for (const node of nodes) {
    const p = saved[node.id];
    if (!p) continue;
    if (!Number.isFinite(p.x) || !Number.isFinite(p.y)) return true;
    const size = SIZES[node.type ?? "package"];
    rects.set(node.id, { left: p.x, top: p.y, right: p.x + size.width, bottom: p.y + size.height });
  }
  for (const edge of edges) {
    const source = rects.get(edge.source);
    const target = rects.get(edge.target);
    if (source && target && source.right + EDGE_GAP > target.left) return true;
  }
  const ordered = [...rects.values()].sort((a, b) => a.top - b.top);
  for (let i = 0; i < ordered.length; i++) {
    const a = ordered[i];
    for (let j = i + 1; j < ordered.length && ordered[j].top < a.bottom; j++) {
      const b = ordered[j];
      if (a.left < b.right && a.right > b.left) return true;
    }
  }
  return false;
}

function median(values: number[]) {
  return values.sort((a, b) => a - b)[Math.floor(values.length / 2)];
}

// Pick the nearest free row in the desired column. Merging blocked intervals
// lets a batch grow above or below existing nodes without shifting any of them.
function freeRow(placed: Node[], node: Node, x: number, y: number, gap: number) {
  const size = SIZES[node.type!];
  const blocked = placed.flatMap((other) => {
    const p = other.position;
    const box = SIZES[other.type!];
    if (p.x + box.width + EDGE_GAP <= x || x + size.width + EDGE_GAP <= p.x) return [];
    return [{ top: p.y - size.height - gap, bottom: p.y + box.height + gap }];
  }).sort((a, b) => a.top - b.top);
  let top = -Infinity;
  let bottom = -Infinity;
  for (const row of blocked) {
    if (row.top >= bottom) {
      if (y <= row.top) break;
      top = row.top;
    }
    bottom = Math.max(bottom, row.bottom);
  }
  if (y <= top || y >= bottom) return y;
  return y - top < bottom - y ? top : bottom;
}

// Reserve enough room for a future config between a package and an agent,
// including when the package has just been imported and has no edges yet.
const MIN_X: Record<string, number> = {
  package: 0,
  config: SIZES.package.width + EDGE_GAP,
  agent: SIZES.package.width + SIZES.config.width + 2 * EDGE_GAP,
};

function placeAdditions(
  placed: Node[], additions: Node[], anchor: NewNodeAnchor | null,
  lanePosition: (node: Node) => Point, edges: GraphSnapshot["edges"],
) {
  const dx = median(placed.map((node) => node.position.x - COLUMN_X[node.type!]));
  const dy = median(placed.map((node) => node.position.y - lanePosition(node).y));
  const target = anchor && Number.isFinite(anchor.x) && Number.isFinite(anchor.y)
    ? additions.find((node) => node.type === anchor.kind) : undefined;
  let needsFit = !target || additions.length > 1;
  for (const node of additions) {
    const type = node.type!;
    const size = SIZES[type];
    const drop = node === target ? anchor : null;
    const column = placed.filter((other) => other.type === type);
    const lane = column.length ? median(column.map((other) => other.position.x)) : COLUMN_X[type] + dx;
    let left = -Infinity;
    let right = Infinity;
    for (const other of placed) {
      const delta = MIN_X[type] - MIN_X[other.type!];
      if (delta > 0) left = Math.max(left, other.position.x + delta);
      if (delta < 0) right = Math.min(right, other.position.x + delta);
    }
    if (left > right) {
      // Hand-positioned lanes may interleave. Only linked nodes impose hard limits.
      left = -Infinity;
      right = Infinity;
      for (const edge of edges) {
        if (edge.target === node.id) {
          const src = placed.find((other) => other.id === edge.source);
          if (src) left = Math.max(left, src.position.x + SIZES[src.type!].width + EDGE_GAP);
        } else if (edge.source === node.id) {
          const dst = placed.find((other) => other.id === edge.target);
          if (dst) right = Math.min(right, dst.position.x - size.width - EDGE_GAP);
        }
      }
    }
    const dropX = drop ? drop.x - size.width / 2 : undefined;
    const x = dropX !== undefined && dropX >= left && dropX <= right
      ? dropX : Math.max(left, Math.min(right, lane));
    const desiredY = drop ? drop.y - size.height / 2 : node.position.y + dy;
    const y = freeRow(placed, node, x, desiredY, drop ? EDGE_GAP : NODE_SEP);
    node.position = { x, y };
    placed.push(node);
    if (x !== dropX || y !== desiredY) needsFit = true;
  }
  return needsFit;
}

export interface ViewportView {
  x: number;
  y: number;
  zoom: number;
  width: number;
  height: number;
}

export interface NewNodeAnchor {
  kind: "package" | "config" | "agent";
  x: number;
  y: number;
}

export function buildFlowGraph(
  snapshot: GraphSnapshot,
  layout: LayoutData,
  viewport: ViewportView,
  anchor: NewNodeAnchor | null = null,
  relayout = false,
): { nodes: Node[]; edges: Edge[]; arranged: boolean } {
  if (snapshot.packages.length === 0) {
    return { nodes: [], edges: [], arranged: false };
  }
  const g = new dagre.graphlib.Graph();
  g.setDefaultEdgeLabel(() => ({}));
  g.setGraph({
    rankdir: "LR",
    nodesep: NODE_SEP,
    ranksep: COLUMN_GAP,
    edgesep: 28,
    marginx: 40,
    marginy: 40,
  });

  const nodeDefs: Node[] = [];
  const nodeIds = new Set<string>();
  // dagre writes x/y back into the label object, so every node needs its own copy.
  for (const item of snapshot.packages) {
    nodeIds.add(item.id);
    g.setNode(item.id, { ...SIZES.package });
    nodeDefs.push({
      id: item.id,
      type: "package",
      data: { kind: "package", item },
      position: { x: 0, y: 0 },
    });
  }
  for (const item of snapshot.configs) {
    nodeIds.add(item.id);
    g.setNode(item.id, { ...SIZES.config });
    nodeDefs.push({
      id: item.id,
      type: "config",
      data: { kind: "config", item },
      position: { x: 0, y: 0 },
    });
  }
  for (const item of snapshot.agents) {
    nodeIds.add(item.id);
    g.setNode(item.id, { ...SIZES.agent });
    nodeDefs.push({
      id: item.id,
      type: "agent",
      data: { kind: "agent", item },
      position: { x: 0, y: 0 },
    });
  }

  // Skip dangling edges so dagre never auto-creates nodes without dimensions.
  const visibleEdges = snapshot.edges.filter(
    (edge) => nodeIds.has(edge.source) && nodeIds.has(edge.target),
  );
  for (const edge of visibleEdges) {
    g.setEdge(edge.source, edge.target);
  }
  // Unconnected nodes (e.g. an agent with no config bound yet) would land in
  // the leftmost rank; give them an invisible edge so they line up in the
  // column of their own kind.
  const connected = new Set<string>();
  for (const edge of visibleEdges) {
    connected.add(edge.source);
    connected.add(edge.target);
  }
  const firstPackage = snapshot.packages[0]?.id;
  const firstConfig = snapshot.configs[0]?.id;
  for (const node of nodeDefs) {
    if (connected.has(node.id)) continue;
    if (node.type === "config" && firstPackage) {
      g.setEdge(firstPackage, node.id, { weight: 0, minlen: 1 });
    } else if (node.type === "agent") {
      if (firstConfig) g.setEdge(firstConfig, node.id, { weight: 0, minlen: 1 });
      else if (firstPackage) g.setEdge(firstPackage, node.id, { weight: 0, minlen: 2 });
    }
  }
  dagre.layout(g);

  // dagre's BK positioning spreads some columns to align edges, leaving
  // uneven vertical gaps; repack each rank tightly around the same center.
  const positions = new Map<string, { x: number; y: number }>();
  const columns = new Map<string, Array<{ id: string; y: number; height: number }>>();
  let minTop = Infinity;
  let maxBottom = -Infinity;
  for (const node of nodeDefs) {
    const pos = g.node(node.id);
    if (!pos) continue;
    const key = node.type ?? "package";
    const { width, height } = SIZES[key];
    positions.set(node.id, { x: COLUMN_X[key] + width / 2, y: pos.y });
    minTop = Math.min(minTop, pos.y - height / 2);
    maxBottom = Math.max(maxBottom, pos.y + height / 2);
    const column = columns.get(key) ?? [];
    column.push({ id: node.id, y: pos.y, height });
    columns.set(key, column);
  }
  const centerY = (minTop + maxBottom) / 2;
  for (const column of columns.values()) {
    column.sort((a, b) => a.y - b.y);
    const total =
      column.reduce((sum, n) => sum + n.height, 0) + NODE_SEP * (column.length - 1);
    let y = centerY - total / 2;
    for (const n of column) {
      positions.get(n.id)!.y = y + n.height / 2;
      y += n.height + NODE_SEP;
    }
  }

  const configById = new Map(snapshot.configs.map((c) => [c.id, c]));
  const cached = layout.nodes ?? {};
  let arranged = relayout || needsArrangement(nodeDefs, visibleEdges, cached);
  const savedPositions = arranged ? {} : cached;

  function lanePosition(node: Node) {
    const pos = positions.get(node.id);
    const size = SIZES[node.type ?? "package"] ?? SIZES.package;
    const x = pos ? pos.x - size.width / 2 : 0;
    const y = pos ? pos.y - size.height / 2 : 0;
    return { x, y };
  }
  const nodes: Node[] = nodeDefs.map((node) => {
    const saved = savedPositions[node.id];
    return { ...node, position: saved ? { x: saved.x, y: saved.y } : lanePosition(node) };
  });

  // A full fit can be useful after adding rows without moving saved nodes.
  // Only an entirely new graph needs to be centered from the viewport.
  const newNodes = nodes.filter((node) => !savedPositions[node.id]);
  if (newNodes.length && newNodes.length < nodes.length) {
    const placed = nodes.filter((node) => savedPositions[node.id]);
    arranged = placeAdditions(placed, newNodes, anchor, lanePosition, visibleEdges);
    const proposed = Object.fromEntries(nodes.map(({ id, position }) => [id, position]));
    // Two pinned endpoints may have no space between them for a new middle node.
    if (needsArrangement(nodes, visibleEdges, proposed)) {
      for (const node of nodes) node.position = lanePosition(node);
      arranged = true;
    }
  } else if (!arranged && newNodes.length > 0) {
    let minX = Infinity;
    let minY = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    for (const node of newNodes) {
      const size = SIZES[node.type ?? "package"] ?? SIZES.package;
      minX = Math.min(minX, node.position.x);
      minY = Math.min(minY, node.position.y);
      maxX = Math.max(maxX, node.position.x + size.width);
      maxY = Math.max(maxY, node.position.y + size.height);
    }
    const zoom =
      Number.isFinite(viewport.zoom) && viewport.zoom > 0 ? viewport.zoom : 1;
    const vx = Number.isFinite(viewport.x) ? viewport.x : 0;
    const vy = Number.isFinite(viewport.y) ? viewport.y : 0;
    const anchorValid =
      anchor !== null && Number.isFinite(anchor.x) && Number.isFinite(anchor.y);
    const anchorNode =
      anchorValid && anchor ? newNodes.find((node) => node.type === anchor.kind) : null;
    let targetX = (viewport.width / 2 - vx) / zoom;
    let targetY = (viewport.height / 2 - vy) / zoom;
    let sourceX = (minX + maxX) / 2;
    let sourceY = (minY + maxY) / 2;
    if (anchorValid && anchor && anchorNode) {
      const size = SIZES[anchorNode.type ?? "package"] ?? SIZES.package;
      targetX = anchor.x;
      targetY = anchor.y;
      sourceX = anchorNode.position.x + size.width / 2;
      sourceY = anchorNode.position.y + size.height / 2;
    }
    const dx = targetX - sourceX;
    const dy = targetY - sourceY;
    for (const node of newNodes) {
      node.position = { x: node.position.x + dx, y: node.position.y + dy };
    }
  }

  const edges: Edge[] = visibleEdges.map((edge) => {
    const sourceConfig = configById.get(edge.source);
    const disabled = edge.kind === "apply" && sourceConfig && !sourceConfig.enabled;
    const style: Record<string, string> = {
      stroke: "var(--muted-foreground)",
      strokeWidth: "2",
      strokeDasharray: disabled ? "6 5" : "0",
      opacity: disabled ? "0.45" : "1",
    };
    return {
      id: edge.id,
      source: edge.source,
      target: edge.target,
      type: "default",
      data: { kind: edge.kind },
      markerEnd: MarkerType.ArrowClosed,
      style,
      class: ["icydog-edge", edge.kind === "apply" && "cursor-pointer"]
        .filter(Boolean)
        .join(" "),
    };
  });

  return { nodes, edges, arranged };
}
