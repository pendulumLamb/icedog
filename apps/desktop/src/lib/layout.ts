import dagre from "@dagrejs/dagre";
import { MarkerType, type Edge, type Node } from "@xyflow/vue";
import type { GraphSnapshot, LayoutData } from "@/api";

const SIZES: Record<string, { width: number; height: number }> = {
  package: { width: 224, height: 90 },
  config: { width: 236, height: 78 },
  agent: { width: 224, height: 78 },
};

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
): { nodes: Node[]; edges: Edge[] } {
  if (snapshot.packages.length === 0) {
    return { nodes: [], edges: [] };
  }
  const g = new dagre.graphlib.Graph();
  g.setDefaultEdgeLabel(() => ({}));
  g.setGraph({
    rankdir: "LR",
    nodesep: 56,
    ranksep: 240,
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

  const configById = new Map(snapshot.configs.map((c) => [c.id, c]));
  const savedPositions = relayout ? {} : (layout.nodes ?? {});

  const nodes: Node[] = nodeDefs.map((node) => {
    const saved = savedPositions[node.id];
    if (saved) {
      return { ...node, position: { x: saved.x, y: saved.y } };
    }
    const pos = g.node(node.id);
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
  if (!relayout && newNodes.length > 0) {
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
      class: ["icedog-edge", edge.kind === "apply" && "cursor-pointer"]
        .filter(Boolean)
        .join(" "),
    };
  });

  return { nodes, edges };
}
