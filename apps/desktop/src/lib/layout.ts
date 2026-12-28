import dagre from "@dagrejs/dagre";
import { MarkerType, type Edge, type Node } from "@xyflow/vue";
import type { GraphSnapshot, LayoutData } from "@/api";

const NODE_SEP = 56;
const COLUMN_GAP = 240;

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
  // Mixing viewport-centered additions with a previous layout can put a
  // configuration behind its agents. Repair partial and broken saved layouts.
  const rects = new Map<string, { left: number; top: number; right: number; bottom: number }>();
  for (const node of nodes) {
    const p = saved[node.id];
    if (!p || !Number.isFinite(p.x) || !Number.isFinite(p.y)) return true;
    const size = SIZES[node.type ?? "package"];
    rects.set(node.id, { left: p.x, top: p.y, right: p.x + size.width, bottom: p.y + size.height });
  }
  for (const edge of edges) {
    if (rects.get(edge.source)!.right + 16 > rects.get(edge.target)!.left) return true;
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
  const arranged = relayout || (
    !anchor && nodeDefs.some((node) => cached[node.id]) &&
    needsArrangement(nodeDefs, visibleEdges, cached)
  );
  const savedPositions = arranged ? {} : cached;

  const nodes: Node[] = nodeDefs.map((node) => {
    const saved = savedPositions[node.id];
    if (saved) {
      return { ...node, position: { x: saved.x, y: saved.y } };
    }
    const pos = positions.get(node.id);
    const size = SIZES[node.type ?? "package"] ?? SIZES.package;
    const x = pos ? pos.x - size.width / 2 : 0;
    const y = pos ? pos.y - size.height / 2 : 0;
    return { ...node, position: { x, y } };
  });

  // Newly added nodes (no saved position) are translated together so their
  // bounding box is centered in the current viewport without changing the
  // user's zoom or pan. A full relayout keeps the dagre origin instead and
  // lets the caller fit the view.
  const newNodes = nodes.filter((node) => !savedPositions[node.id]);
  if (!arranged && newNodes.length > 0) {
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
