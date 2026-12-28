import { computed, ref } from "vue";
import { acceptHMRUpdate, defineStore } from "pinia";
import { toast } from "vue-sonner";
import type { Edge, Node } from "@xyflow/vue";
import {
  fetchGraph,
  getStateInfo,
  loadLayout,
  saveLayout,
  setConfigEnabled,
  type ConfigNode,
  type GraphEdge,
  type GraphSnapshot,
  type LayoutData,
  type StateInfo,
} from "@/api";
import { buildFlowGraph, type NewNodeAnchor } from "@/lib/layout";
import { localizeError, t } from "@/lib/i18n";

type BindingTarget = { agentId: string } | { project: string; config: string };

function bindingIsPending(target: BindingTarget, before: GraphSnapshot | null, next: GraphSnapshot) {
  if ("agentId" in target) {
    return next.agents.some((agent) =>
      agent.scope === "project" && agent.status === "pending" &&
      (agent.id === target.agentId || agent.id === `agent:${target.agentId}`),
    );
  }
  // The backend canonicalizes the selected path. A newly added binding also
  // identifies the target if the picker used an alias for that directory.
  const projects = next.agents.filter((agent) =>
    agent.scope === "project" && agent.configs.includes(target.config),
  );
  const matching = projects.find((agent) => agent.target === target.project)
    ?? projects.find((agent) => before && !before.agents.some(
      (old) => old.id === agent.id && old.configs.includes(target.config),
    ));
  return matching?.status === "pending";
}

export const useGraphStore = defineStore("graph", () => {
  const snapshot = ref<GraphSnapshot | null>(null);
  const layout = ref<LayoutData>({});
  const nodes = ref<Node[]>([]);
  const edges = ref<Edge[]>([]);
  const selectedId = ref<string | null>(null);
  const selectedType = ref<"node" | "edge" | null>(null);
  const loading = ref(false);
  const stateInfo = ref<StateInfo | null>(null);
  const stateDir = computed(() => stateInfo.value?.path || "");
  const viewport = ref({ x: 0, y: 0, zoom: 1 });
  let pendingAnchor: NewNodeAnchor | null = null;
  const busy = ref(false);
  const operation = ref("");
  let readVersion = 0;

  function beginAction(message = t("actions.saving")) {
    if (busy.value || loading.value) {
      toast.info(operation.value || t("actions.loading"));
      return false;
    }
    busy.value = true;
    operation.value = message;
    return true;
  }

  function endAction() {
    pendingAnchor = null;
    busy.value = false;
    operation.value = "";
  }

  function structureSignature(snapshot: GraphSnapshot): string {
    const nodes = [
      ...snapshot.packages.map((p) => p.id),
      ...snapshot.configs.map((c) => c.id),
      ...snapshot.agents.map((a) => a.id),
    ].sort();
    const edges = snapshot.edges.map((e) => e.id).sort();
    return `${nodes.join("|")}#${edges.join("|")}`;
  }

  function setPendingAnchor(anchor: NewNodeAnchor | null) {
    pendingAnchor = anchor;
  }

  const selectedNode = computed(() => {
    if (selectedType.value !== "node" || !selectedId.value || !snapshot.value) return null;
    return nodes.value.find((n) => n.id === selectedId.value) ?? null;
  });

  const selectedEdge = computed<GraphEdge | null>(() => {
    if (selectedType.value !== "edge" || !selectedId.value || !snapshot.value) return null;
    return snapshot.value.edges.find((e) => e.id === selectedId.value) ?? null;
  });

  function rebuild(relayout = false) {
    if (!snapshot.value || snapshot.value.packages.length === 0) {
      nodes.value = [];
      edges.value = [];
      if (snapshot.value) {
        const agentIds = new Set(snapshot.value.agents.map((a) => a.id));
        const current = layout.value.nodes ?? {};
        const pruned = Object.fromEntries(
          Object.entries(current).filter(([id]) => agentIds.has(id)),
        );
        if (Object.keys(pruned).length !== Object.keys(current).length) {
          layout.value = { ...layout.value, nodes: pruned };
          void saveLayout(layout.value).catch(() => undefined);
        }
        clearSelection();
      }
      return false;
    }
    const activeIds = new Set<string>();
    for (const item of snapshot.value.packages) activeIds.add(item.id);
    for (const item of snapshot.value.configs) activeIds.add(item.id);
    for (const item of snapshot.value.agents) activeIds.add(item.id);
    const savedNodes: Record<string, { x: number; y: number }> = {};
    for (const [id, pos] of Object.entries(layout.value.nodes ?? {})) {
      if (activeIds.has(id) && Number.isFinite(pos?.x) && Number.isFinite(pos?.y)) {
        savedNodes[id] = pos;
      }
    }
    const baseLayout = relayout
      ? { ...layout.value, nodes: {} }
      : { ...layout.value, nodes: savedNodes };
    const flow = buildFlowGraph(
      snapshot.value,
      baseLayout,
      {
        ...viewport.value,
        width: window.innerWidth,
        height: Math.max(1, window.innerHeight - 44),
      },
      relayout ? null : pendingAnchor,
      relayout,
    );
    pendingAnchor = null;
    const positions: Record<string, { x: number; y: number }> = relayout
      ? {}
      : { ...savedNodes };
    for (const node of flow.nodes) {
      positions[node.id] = {
        x: Math.round(node.position.x),
        y: Math.round(node.position.y),
      };
    }
    layout.value = { ...layout.value, nodes: positions };
    nodes.value = flow.nodes;
    edges.value = flow.edges;
    void saveLayout(layout.value).catch(() => undefined);
    if (
      selectedType.value === "node" &&
      selectedId.value &&
      !nodes.value.some((n) => n.id === selectedId.value)
    ) {
      clearSelection();
    }
    if (
      selectedType.value === "edge" &&
      selectedId.value &&
      !edges.value.some((e) => e.id === selectedId.value)
    ) {
      clearSelection();
    }
    return flow.arranged;
  }

  function arrange() {
    rebuild(true);
  }

  function setViewport(next: { x: number; y: number; zoom: number }) {
    viewport.value = { x: next.x, y: next.y, zoom: next.zoom };
  }

  function applySnapshot(next: GraphSnapshot, options: { relayout?: boolean } = {}) {
    // A late read from the file watcher must never replace a newer result.
    readVersion += 1;
    loading.value = false;
    const prev = snapshot.value;
    snapshot.value = next;
    if (next.applyErrors?.length) {
      toast.warning(t("toast.writeFailed", { count: next.applyErrors.length }), {
        description: localizeError(next.applyErrors[0]),
        duration: 8000,
      });
    }
    if (pendingAnchor && prev && layout.value.nodes) {
      const kind = pendingAnchor.kind;
      const before = new Set(
        kind === "package"
          ? prev.packages.map((p) => p.id)
          : kind === "config"
            ? prev.configs.map((c) => c.id)
            : prev.agents.map((a) => a.id),
      );
      const added = (
        kind === "package" ? next.packages : kind === "config" ? next.configs : next.agents
      )
        .map((item) => item.id)
        .filter((id) => !before.has(id));
      if (added.length > 0) {
        const nodes = { ...layout.value.nodes };
        let changed = false;
        for (const id of added) {
          if (id in nodes) {
            delete nodes[id];
            changed = true;
          }
        }
        if (changed) layout.value = { ...layout.value, nodes };
      }
    }
    return rebuild(options.relayout === true);
  }

  async function refresh(options: { relayout?: boolean } = {}): Promise<boolean | null> {
    const version = ++readVersion;
    loading.value = true;
    try {
      const next = await fetchGraph();
      if (version !== readVersion) return null;
      const prev = snapshot.value;
      const structureChanged =
        prev !== null &&
        pendingAnchor === null &&
        !busy.value &&
        structureSignature(prev) !== structureSignature(next);
      return applySnapshot(next, { relayout: options.relayout === true || structureChanged });
    } catch (err) {
      if (version === readVersion) toast.error(t("toast.loadFailed", { message: localizeError(err) }));
      return null;
    } finally {
      if (version === readVersion) loading.value = false;
    }
  }

  async function init() {
    loading.value = true;
    try {
      layout.value = await loadLayout();
    } catch {
      layout.value = {};
    }
    try {
      stateInfo.value = await getStateInfo();
    } catch {
      stateInfo.value = null;
    }
    await refresh();
  }

  async function runAction(
    action: () => Promise<GraphSnapshot>,
    successMessage?: string,
    binding?: BindingTarget,
  ): Promise<boolean> {
    if (!beginAction()) return false;
    try {
      const before = snapshot.value;
      const next = await action();
      applySnapshot(next);
      // The binding is saved even if writing to a client failed or must wait.
      // applySnapshot already reports write failures.
      if (next.applyErrors?.length) return true;
      if (binding && bindingIsPending(binding, before, next)) {
        toast.warning(t("project.bindingPending"), { description: t("project.activationHint") });
      } else if (successMessage) {
        toast.success(successMessage);
      }
      return true;
    } catch (err) {
      toast.error(localizeError(err));
      return false;
    } finally {
      endAction();
    }
  }

  async function toggleConfig(config: ConfigNode, enabled: boolean) {
    const name = config.name;
    const ok = await runAction(() => setConfigEnabled(name, enabled));
    const next = snapshot.value;
    if (!ok || !next || next.applyErrors?.length) return;
    const title = t(enabled ? "config.enabledToast" : "config.disabledToast", { name });
    if (config.packageKind !== "mcp") {
      toast.success(title);
      return;
    }
    const targets = next.agents.filter((agent) => agent.configs.includes(name));
    const pending = targets.filter((agent) => agent.status === "pending").length;
    if (pending) {
      toast.warning(t("project.applyPending", { count: pending }), {
        description: t("project.activationHint"),
      });
    } else if (!targets.length) {
      toast.info(title, { description: t("config.noTargets") });
    } else if (targets.some((agent) => agent.status !== "ok")) {
      toast.warning(t("toast.unresolved", {
        count: targets.filter((agent) => agent.status !== "ok").length,
      }));
    } else {
      toast.success(title, {
        description: t(enabled ? "config.mcpWritten" : "config.mcpRemoved", {
          count: targets.length,
        }),
        duration: 7000,
      });
    }
  }

  function selectNode(id: string) {
    selectedType.value = "node";
    selectedId.value = id;
  }

  function selectEdge(id: string) {
    selectedType.value = "edge";
    selectedId.value = id;
  }

  function clearSelection() {
    selectedType.value = null;
    selectedId.value = null;
  }

  function savePositions() {
    const positions: Record<string, { x: number; y: number }> = {};
    for (const node of nodes.value) {
      positions[node.id] = { x: Math.round(node.position.x), y: Math.round(node.position.y) };
    }
    layout.value = { ...layout.value, nodes: positions };
    saveLayout(layout.value).catch(() => undefined);
  }

  return {
    snapshot,
    layout,
    nodes,
    edges,
    selectedId,
    selectedType,
    selectedNode,
    selectedEdge,
    loading,
    busy,
    operation,
    beginAction,
    endAction,
    stateDir,
    stateInfo,
    viewport,
    setViewport,
    setPendingAnchor,
    init,
    refresh,
    applySnapshot,
    arrange,
    runAction,
    toggleConfig,
    selectNode,
    selectEdge,
    clearSelection,
    savePositions,
  };
});

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useGraphStore, import.meta.hot));
}
