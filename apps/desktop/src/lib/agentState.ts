import type { Node } from "@xyflow/vue";
import type { AgentNode, GraphSnapshot } from "@/api";

export function summarizeTargets(agents: Pick<AgentNode, "status">[]) {
  let pending = 0;
  let unresolved = 0;
  for (const { status } of agents) {
    // "empty" is expected for unbound agents and after disabling the last config.
    if (status === "pending") pending++;
    else if (status !== "ok" && status !== "empty") unresolved++;
  }
  return { pending, unresolved };
}

export function inspectorNode(snapshot: GraphSnapshot, nodes: Node[], id: string): Pick<Node, "id" | "data"> | null {
  if (snapshot.packages.length) return nodes.find((node) => node.id === id) ?? null;
  // Onboarding replaces the canvas until the first import. Both the tray and
  // the onboarding list can still open a detected agent's plugin inspector.
  const item = snapshot.agents.find((agent) => agent.id === id);
  return item ? { id, data: { kind: "agent", item } } : null;
}
