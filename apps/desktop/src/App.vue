<script setup lang="ts">
import { computed, defineComponent, h, onBeforeUnmount, onMounted, ref } from "vue";
import { storeToRefs } from "pinia";
import { toast } from "vue-sonner";
import {
  VueFlow,
  Background,
  MiniMap,
  Panel,
} from "@xyflow/vue";
import "@xyflow/vue/style.css";
import {
  CircleHelp,
  Copy,
  Eye,
  FolderOpen,
  FolderPlus,
  Link2,
  Minus,
  Play,
  Plus,
  Power,
  RefreshCw,
  Scan,
  Settings as SettingsIcon,
  Square,
  Stethoscope,
  X,
} from "@lucide/vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import {
  addProjectAgent,
  applyAll,
  bindAgentConfig,
  createConfig,
  importPackage,
  openStateDir,
  openStoreDir,
  runDoctor,
  setConfigEnabled,
} from "@/api";
import { useGraphStore } from "@/stores/graph";
import { agentDisplayLabel, localizeError, t } from "@/lib/i18n";
import {
  locale,
  setLocale,
  setTheme,
  theme,
  type Locale,
  type Theme,
} from "@/lib/settings";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Toaster } from "@/components/ui/sonner";
import InspectorSheet from "@/components/InspectorSheet.vue";
import ConnectionLine from "@/components/ConnectionLine.vue";
import HintTooltip from "@/components/HintTooltip.vue";
import PackageNode from "@/components/nodes/PackageNode.vue";
import ConfigNode from "@/components/nodes/ConfigNode.vue";
import AgentNode from "@/components/nodes/AgentNode.vue";

const store = useGraphStore();
const { nodes, edges } = storeToRefs(store);
const appWindow = getCurrentWindow();
const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;

const settingsOpen = ref(false);
const helpOpen = ref(false);
const storePath = computed(() => {
  const dir = store.stateDir;
  if (!dir) return "";
  const sep = dir.includes("\\") ? "\\" : "/";
  return `${dir.replace(/[\\/]+$/, "")}${sep}store`;
});
const languageLabel = computed(() => (locale.value === "zh" ? "中文" : "English"));
const themeLabel = computed(() =>
  t(
    theme.value === "system"
      ? "settings.themeSystem"
      : theme.value === "dark"
        ? "settings.themeDark"
        : "settings.themeLight",
  ),
);
const importOpen = ref(false);
const importForm = ref({ source: "", name: "" });
const creatingImport = ref(false);

const createOpen = ref(false);
const createForm = ref({ name: "" });
const createPackage = ref("");
const creatingConfig = ref(false);

const projectOpen = ref(false);
const projectForm = ref({ client: "claude-code", project: "" });
const addingProject = ref(false);

const applying = ref(false);
const flowRef = ref<any>(null);
const connecting = ref(false);
const connectingNodeId = ref<string | null>(null);
const panPressed = ref(false);
const canvasRef = ref<HTMLElement | null>(null);
const pointerWorld = ref<{ x: number; y: number } | null>(null);
const canvasMenu = ref<{ x: number; y: number } | null>(null);
const actionMenu = ref<{
  x: number;
  y: number;
  nodeId: string;
  targetId?: string;
} | null>(null);

const actionNode = computed(() =>
  actionMenu.value ? (store.nodes.find((n) => n.id === actionMenu.value?.nodeId) ?? null) : null,
);
const activeActionNodeId = computed(
  () => connectingNodeId.value ?? actionMenu.value?.nodeId ?? null,
);
const actionNodeData = computed(() => (actionNode.value ? (actionNode.value.data as NodeData) : null));
const actionNodeLabel = computed(() => {
  const data = actionNodeData.value;
  if (!data) return "";
  return data.kind === "agent" ? data.item.label : data.item.name;
});
const actionTargetData = computed(() => {
  if (!actionMenu.value?.targetId) return null;
  const target = store.nodes.find((n) => n.id === actionMenu.value?.targetId);
  return target ? (target.data as NodeData) : null;
});

type NodeData =
  | { kind: "package"; item: import("@/api").PackageNode }
  | { kind: "config"; item: import("@/api").ConfigNode }
  | { kind: "agent"; item: import("@/api").AgentNode };

const configBindableAgents = computed(() => {
  const data = actionNodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return [];
  return store.snapshot.agents.filter((agent) => {
    if (agent.configs.includes(data.item.name)) return false;
    return !agent.configs.some((cfgName) => {
      const cfg = store.snapshot?.configs.find((c) => c.name === cfgName);
      return cfg?.package === data.item.package;
    });
  });
});

const agentBindableConfigs = computed(() => {
  const data = actionNodeData.value;
  if (!data || data.kind !== "agent" || !store.snapshot) return [];
  const boundNames = new Set(data.item.configs);
  const boundPackages = new Set(
    data.item.configs
      .map((name) => store.snapshot?.configs.find((c) => c.name === name)?.package)
      .filter((v): v is string => Boolean(v)),
  );
  return store.snapshot.configs.filter(
    (c) => !boundNames.has(c.name) && !boundPackages.has(c.package),
  );
});

const directTargetAction = computed<{ label: string; run: () => Promise<void> } | null>(() => {
  const source = actionNodeData.value;
  const target = actionTargetData.value;
  if (!source || !target || !store.snapshot) return null;
  if (source.kind === "config" && target.kind === "agent") {
    if (target.item.configs.includes(source.item.name)) return null;
    const hasSamePackage = target.item.configs.some((cfgName) => {
      const cfg = store.snapshot?.configs.find((c) => c.name === cfgName);
      return cfg?.package === source.item.package;
    });
    if (hasSamePackage) return null;
    return {
      label: t("menu.bindConfigTo", {
        config: source.item.name,
        agent: agentDisplayLabel(target.item),
      }),
      run: async () => {
        const ok = await store.runAction(
          () => bindAgentConfig(target.item.id.replace("agent:", ""), source.item.name),
          t("toast.bound"),
        );
        if (ok) closeMenus();
      },
    };
  }
  return null;
});

onMounted(async () => {
  window.addEventListener("pointerdown", closeMenus);
  window.addEventListener("pointerup", stopConnecting);
  window.addEventListener("keydown", onKeydown);
  try {
    isMaximized.value = await appWindow.isMaximized();
    unlistenResize = await appWindow.onResized(async () => {
      try {
        isMaximized.value = await appWindow.isMaximized();
      } catch {
        // ignore when not running inside Tauri
      }
    });
  } catch {
    // ignore when not running inside Tauri
  }
  await store.init();
});

onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", closeMenus);
  window.removeEventListener("pointerup", stopConnecting);
  window.removeEventListener("keydown", onKeydown);
  unlistenResize?.();
});

async function minimizeWindow() {
  try {
    await appWindow.minimize();
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function toggleMaximizeWindow() {
  try {
    await appWindow.toggleMaximize();
    isMaximized.value = await appWindow.isMaximized();
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function closeWindow() {
  try {
    await appWindow.close();
  } catch (err) {
    toast.error(localizeError(err));
  }
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") closeMenus();
}

function zoomInCanvas() {
  if (store.viewport.zoom >= 2) return;
  flowRef.value?.zoomIn();
}

function zoomOutCanvas() {
  if (store.viewport.zoom <= 0.25) return;
  flowRef.value?.zoomOut();
}

function fitCanvasView() {
  flowRef.value?.fitView();
}

function closeMenus() {
  canvasMenu.value = null;
  actionMenu.value = null;
}

function toWorldPosition(clientX: number, clientY: number) {
  const rect = canvasRef.value?.getBoundingClientRect();
  const left = rect?.left ?? 0;
  const top = rect?.top ?? 0;
  const vp = store.viewport ?? { x: 0, y: 0, zoom: 1 };
  const zoom = Number.isFinite(vp.zoom) && vp.zoom > 0 ? vp.zoom : 1;
  const vx = Number.isFinite(vp.x) ? vp.x : 0;
  const vy = Number.isFinite(vp.y) ? vp.y : 0;
  return {
    x: (clientX - left - vx) / zoom,
    y: (clientY - top - vy) / zoom,
  };
}

function openImportDialog() {
  closeMenus();
  importForm.value = { source: "", name: "" };
  importOpen.value = true;
}

function onCanvasContextMenu(event: MouseEvent) {
  event.preventDefault();
  event.stopPropagation();
  const target = event.target as Element | null;
  if (
    target?.closest(
      ".vue-flow__node, .vue-flow__edge, .vue-flow__handle, .vue-flow__controls, .vue-flow__minimap, .vue-flow__panel",
    )
  ) {
    closeMenus();
    return;
  }
  actionMenu.value = null;
  canvasMenu.value = { x: event.clientX, y: event.clientY };
  try {
    pointerWorld.value = toWorldPosition(event.clientX, event.clientY);
  } catch {
    pointerWorld.value = null;
  }
}

function startConnecting(payload: any) {
  connecting.value = true;
  connectingNodeId.value = payload?.nodeId ?? null;
}

function stopConnecting() {
  connecting.value = false;
  connectingNodeId.value = null;
  panPressed.value = false;
}

function onCanvasPointerDown(event: PointerEvent) {
  if (event.button !== 0) return;
  const target = event.target as Element | null;
  if (
    target?.closest(
      ".vue-flow__node, .vue-flow__edge, .vue-flow__handle, .vue-flow__controls, .vue-flow__minimap, .vue-flow__panel, button, input, select, textarea, a",
    )
  ) {
    return;
  }
  panPressed.value = true;
}

function onConnectEnd(event: any) {
  connecting.value = false;
  connectingNodeId.value = null;
  const state = event?.connectionState;
  const fromNode = state?.fromNode;
  if (!fromNode?.id) return;
  const pointer = event?.event;
  const clientX = pointer?.clientX ?? pointer?.changedTouches?.[0]?.clientX ?? window.innerWidth / 2;
  const clientY = pointer?.clientY ?? pointer?.changedTouches?.[0]?.clientY ?? window.innerHeight / 2;
  pointerWorld.value = toWorldPosition(clientX, clientY);
  canvasMenu.value = null;
  actionMenu.value = {
    x: clientX,
    y: clientY,
    nodeId: fromNode.id,
    targetId: state?.toNode?.id,
  };
}

function menuStyle(menu: { x: number; y: number }, width: number, height: number) {
  const left = Math.max(8, Math.min(menu.x, window.innerWidth - width - 8));
  const top = Math.max(8, Math.min(menu.y, window.innerHeight - height - 8));
  return { left: `${left}px`, top: `${top}px` };
}

function openCreateConfig(pkg: string) {
  closeMenus();
  createPackage.value = pkg;
  createForm.value = { name: "" };
  createOpen.value = true;
}

function openAddProject() {
  closeMenus();
  projectForm.value = { client: "claude-code", project: "" };
  projectOpen.value = true;
}

function openNodePanel() {
  if (!actionMenu.value) return;
  store.selectNode(actionMenu.value.nodeId);
  closeMenus();
}

function onNodeClick(payload: { event: Event; node: { id: string } }) {
  const target = payload.event.target as HTMLElement | null;
  if (target?.closest(".icedog-tail-handle")) return;
  store.selectNode(payload.node.id);
}

async function pickLocalFolder() {
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("import.pickFolderTitle"),
    });
    if (typeof selected === "string") {
      importForm.value.source = selected;
    }
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function submitImport() {
  if (!importForm.value.source.trim()) {
    toast.error(t("import.sourceRequired"));
    return;
  }
  creatingImport.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "package", ...pointerWorld.value });
    }
    const outcome = await importPackage({
      source: importForm.value.source.trim(),
      name: importForm.value.name.trim() || null,
    });
    store.applySnapshot(outcome.snapshot);
    if (outcome.alreadyImportedInto) {
      const packageName = outcome.alreadyImportedInto;
      toast.info(
        defineComponent({
          setup() {
            return () =>
              h("span", { class: "inline-flex items-center gap-1.5" }, [
                h("span", t("import.alreadyIn")),
                h(
                  "span",
                  {
                    class:
                      "rounded-md bg-foreground/10 px-1.5 py-0.5 font-mono text-xs font-semibold text-foreground ring-1 ring-foreground/15",
                  },
                  packageName,
                ),
              ]);
          },
        }),
      );
    } else {
      toast.success(t(outcome.updated ? "import.updated" : "import.imported"));
    }
    importOpen.value = false;
    importForm.value = { source: "", name: "" };
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(localizeError(err));
  } finally {
    creatingImport.value = false;
  }
}

async function submitCreateConfig() {
  const { name } = createForm.value;
  const pkg = createPackage.value;
  if (!name.trim() || !pkg) {
    toast.error(t("config.required"));
    return;
  }
  creatingConfig.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "config", ...pointerWorld.value });
    }
    const ok = await store.runAction(
      () => createConfig(name.trim(), pkg),
      t("config.created"),
    );
    if (!ok) store.setPendingAnchor(null);
    if (ok) createOpen.value = false;
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(localizeError(err));
  } finally {
    creatingConfig.value = false;
  }
}

async function submitAddProject() {
  const { client, project } = projectForm.value;
  if (!project.trim()) {
    toast.error(t("project.required"));
    return;
  }
  addingProject.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "agent", ...pointerWorld.value });
    }
    const ok = await store.runAction(
      () => addProjectAgent(client, project.trim()),
      t("project.added"),
    );
    if (!ok) store.setPendingAnchor(null);
    if (ok) {
      projectOpen.value = false;
      projectForm.value = { client: "claude-code", project: "" };
    }
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(localizeError(err));
  } finally {
    addingProject.value = false;
  }
}

async function menuToggleConfig() {
  const data = actionNodeData.value;
  if (!data || data.kind !== "config") return;
  closeMenus();
  await store.runAction(
    () => setConfigEnabled(data.item.name, !data.item.enabled),
    t(!data.item.enabled ? "config.enabledToast" : "config.disabledToast", {
      name: data.item.name,
    }),
  );
}

async function menuBindAgent(agentId: string) {
  const data = actionNodeData.value;
  if (!data || data.kind !== "config") return;
  closeMenus();
  await store.runAction(() => bindAgentConfig(agentId, data.item.name), t("toast.bound"));
}

async function menuBindConfig(configName: string) {
  const data = actionNodeData.value;
  if (!data || data.kind !== "agent") return;
  closeMenus();
  await store.runAction(
    () => bindAgentConfig(data.item.id.replace("agent:", ""), configName),
    t("toast.bound"),
  );
}

async function revealStateDir() {
  try {
    await openStateDir();
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function openStoreFolder() {
  try {
    await openStoreDir();
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function applyEverything() {
  applying.value = true;
  try {
    const report = await applyAll();
    await store.refresh();
    if (report.errors.length > 0) {
      toast.error(t("toast.applyErrors", { count: report.errors.length }));
      for (const err of report.errors.slice(0, 3)) toast.error(localizeError(err));
    } else if (report.changed.length > 0) {
      toast.success(t("toast.applied", { count: report.changed.length }));
    } else {
      toast.info(t("toast.upToDate"));
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    applying.value = false;
  }
}

async function checkDoctor() {
  try {
    const report = await runDoctor(true);
    await store.refresh();
    for (const diag of report.diagnostics) {
      toast.info(`[${diag.level}] ${diag.message}`);
    }
    if (report.errors.length > 0) {
      toast.error(localizeError(report.errors[0]));
    } else if (report.changed.length > 0) {
      toast.success(t("toast.doctorFixed", { count: report.changed.length }));
    } else if (report.diagnostics.length === 0) {
      toast.success(t("toast.doctorClean"));
    }
  } catch (err) {
    toast.error(localizeError(err));
  }
}
</script>

<template>
  <div class="flex h-screen flex-col bg-background text-foreground">
    <header
      class="flex h-11 select-none items-center justify-between gap-3 border-b border-border pl-4 pr-0"
      data-tauri-drag-region
    >
      <div class="pointer-events-none flex min-w-0 items-center gap-2.5">
        <span class="text-sm font-semibold tracking-tight">icedog</span>
        <div v-if="store.stateDir" class="pointer-events-auto flex min-w-0 items-center gap-1">
          <HintTooltip :content="store.stateDir" side="bottom">
            <span
              class="pointer-events-auto hidden truncate font-mono text-[11px] text-muted-foreground xl:inline"
            >
              {{ store.stateDir }}
            </span>
          </HintTooltip>
          <HintTooltip :content="t('actions.openFolder')" side="bottom">
            <button
              type="button"
              :aria-label="t('actions.openFolder')"
              class="pointer-events-auto flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="revealStateDir"
            >
              <FolderOpen class="size-3.5" />
            </button>
          </HintTooltip>
        </div>
      </div>
      <div class="flex h-full items-center gap-2">
        <div class="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" :disabled="store.loading" @click="store.refresh()">
            <RefreshCw class="size-3.5" :class="store.loading && 'animate-spin'" />
            {{ t("actions.refresh") }}
          </Button>
          <Button variant="ghost" size="sm" @click="checkDoctor">
            <Stethoscope class="size-3.5" /> {{ t("actions.doctor") }}
          </Button>
          <Button size="sm" :disabled="applying" @click="applyEverything">
            <Play class="size-3.5" /> {{ t("actions.apply") }}
          </Button>
          <HintTooltip :content="t('actions.settings')" side="bottom">
            <button
              type="button"
              :aria-label="t('actions.settings')"
              class="flex size-8 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="settingsOpen = true"
            >
              <SettingsIcon class="size-4" />
            </button>
          </HintTooltip>
        </div>
        <div class="flex h-full items-stretch">
          <HintTooltip :content="t('tooltip.minimize')" side="bottom">
            <button
              type="button"
              :aria-label="t('tooltip.minimize')"
              class="flex h-11 w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="minimizeWindow"
            >
              <Minus class="size-4" />
            </button>
          </HintTooltip>
          <HintTooltip :content="t(isMaximized ? 'tooltip.restore' : 'tooltip.maximize')" side="bottom">
            <button
              type="button"
              :aria-label="t(isMaximized ? 'tooltip.restore' : 'tooltip.maximize')"
              class="flex h-11 w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="toggleMaximizeWindow"
            >
              <Copy v-if="isMaximized" class="size-3.5" />
              <Square v-else class="size-3.5" />
            </button>
          </HintTooltip>
          <HintTooltip :content="t('tooltip.close')" side="bottom">
            <button
              type="button"
              :aria-label="t('tooltip.close')"
              class="flex h-11 w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-destructive hover:text-white"
              @click.stop="closeWindow"
            >
              <X class="size-4" />
            </button>
          </HintTooltip>
        </div>
      </div>
    </header>

    <main
      ref="canvasRef"
      class="relative min-h-0 flex-1"
      :class="[connecting && 'is-connecting', panPressed && 'is-pan-pressed']"
      @pointerdown="onCanvasPointerDown"
      @contextmenu="onCanvasContextMenu"
    >
      <VueFlow
        ref="flowRef"
        v-model:nodes="nodes"
        v-model:edges="edges"
        :delete-key-code="null"
        :zoom-on-double-click="false"
        :connect-on-click="false"
        :connection-drag-threshold="0"
        :pro-options="{ hideAttribution: true }"
        :min-zoom="0.25"
        :max-zoom="2"
        @viewport-change="store.setViewport"
        @connect-start="startConnecting"
        @connect-end="onConnectEnd"
        @node-click="onNodeClick"
        @edge-click="(e) => store.selectEdge(e.edge.id)"
        @pane-click="store.clearSelection()"
        @node-drag-stop="store.savePositions()"
      >
        <template #node-package="props">
          <PackageNode v-bind="props" :active="props.id === activeActionNodeId" />
        </template>
        <template #node-config="props">
          <ConfigNode v-bind="props" :active="props.id === activeActionNodeId" />
        </template>
        <template #node-agent="props">
          <AgentNode v-bind="props" :active="props.id === activeActionNodeId" />
        </template>
        <template #connection-line="props">
          <ConnectionLine v-bind="props" />
        </template>
        <Background />
        <Panel position="bottom-left" class="vue-flow__controls">
          <HintTooltip :content="t('actions.help')" side="right">
            <button
              type="button"
              :aria-label="t('actions.help')"
              class="vue-flow__controls-help"
              @click="helpOpen = true"
            >
              <CircleHelp />
            </button>
          </HintTooltip>
          <div class="vue-flow__controls-group">
            <HintTooltip :content="t('tooltip.zoomIn')" side="right">
              <button
                type="button"
                :aria-label="t('tooltip.zoomIn')"
                class="vue-flow__controls-button"
                :aria-disabled="store.viewport.zoom >= 2"
                @click="zoomInCanvas"
              >
                <Plus />
              </button>
            </HintTooltip>
            <HintTooltip :content="t('tooltip.zoomOut')" side="right">
              <button
                type="button"
                :aria-label="t('tooltip.zoomOut')"
                class="vue-flow__controls-button"
                :aria-disabled="store.viewport.zoom <= 0.25"
                @click="zoomOutCanvas"
              >
                <Minus />
              </button>
            </HintTooltip>
            <HintTooltip :content="t('tooltip.fitView')" side="right">
              <button
                type="button"
                :aria-label="t('tooltip.fitView')"
                class="vue-flow__controls-button"
                @click="fitCanvasView"
              >
                <Scan />
              </button>
            </HintTooltip>
          </div>
        </Panel>
        <MiniMap pannable zoomable aria-label="" />
      </VueFlow>

      <div
        v-if="store.snapshot && store.snapshot.packages.length === 0"
        class="pointer-events-none absolute inset-0 flex items-center justify-center bg-muted/40"
      >
        <div class="text-base font-medium text-foreground/85">{{ t("canvas.emptyHint") }}</div>
      </div>
    </main>

    <!-- Canvas context menu -->
    <div
      v-if="canvasMenu"
      class="fixed z-50 min-w-[168px] rounded-md border border-border bg-popover p-1 text-popover-foreground shadow-md"
      :style="menuStyle(canvasMenu, 176, 52)"
      @pointerdown.stop
      @click.stop
      @contextmenu.prevent
    >
      <button
        type="button"
        class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent hover:text-accent-foreground"
        @click="openImportDialog"
      >
        <Plus class="size-3.5" /> {{ t("canvas.addPackage") }}
      </button>
    </div>

    <!-- Node tail-drag action menu -->
    <div
      v-if="actionMenu && actionNodeData"
      class="fixed z-50 max-h-[360px] w-[260px] overflow-y-auto rounded-md border border-border bg-popover p-1 text-popover-foreground shadow-md"
      :style="menuStyle(actionMenu, 260, 320)"
      @pointerdown.stop
      @click.stop
      @contextmenu.prevent
    >
      <div class="px-2 py-1 text-[11px] font-medium text-muted-foreground">
        {{ t(`kind.${actionNodeData.kind}`) }} · {{ actionNodeLabel }}
      </div>

      <button
        v-if="directTargetAction"
        type="button"
        class="flex w-full items-center gap-2 rounded-sm bg-accent/60 px-2 py-1.5 text-left text-sm hover:bg-accent"
        @click="directTargetAction.run"
      >
        <Link2 class="size-3.5 shrink-0" />
        <span>{{ directTargetAction.label }}</span>
      </button>

      <!-- Package -->
      <template v-if="actionNodeData.kind === 'package'">
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openCreateConfig(actionNodeData.item.name)"
        >
          <Plus class="size-3.5" /> {{ t("menu.newConfig") }}
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> {{ t("menu.viewDetails") }}
        </button>
      </template>

      <!-- Config -->
      <template v-else-if="actionNodeData.kind === 'config'">
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="menuToggleConfig"
        >
          <Power class="size-3.5" />
          {{ t(actionNodeData.item.enabled ? "menu.disableConfig" : "menu.enableConfig") }}
        </button>

        <template v-if="configBindableAgents.length > 0">
          <div class="my-1 h-px bg-border" />
          <div class="px-2 py-1 text-[11px] text-muted-foreground">{{ t("menu.bindToAgent") }}</div>
          <button
            v-for="agent in configBindableAgents"
            :key="agent.id"
            type="button"
            class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
            @click="menuBindAgent(agent.id.replace('agent:', ''))"
          >
            <Link2 class="size-3.5 shrink-0" />
            <span class="truncate">{{ agentDisplayLabel(agent) }}</span>
          </button>
        </template>

        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openAddProject"
        >
          <FolderPlus class="size-3.5" /> {{ t("menu.addProjectAgent") }}
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> {{ t("menu.openConfigPanel") }}
        </button>
      </template>

      <!-- Agent -->
      <template v-else-if="actionNodeData.kind === 'agent'">
        <template v-if="agentBindableConfigs.length > 0">
          <div class="px-2 py-1 text-[11px] text-muted-foreground">{{ t("menu.bindConfigs") }}</div>
          <button
            v-for="cfg in agentBindableConfigs"
            :key="cfg.id"
            type="button"
            class="flex w-full items-start gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
            @click="menuBindConfig(cfg.name)"
          >
            <Link2 class="mt-0.5 size-3.5 shrink-0" />
            <span class="min-w-0">
              <span class="block truncate">{{ cfg.name }}</span>
              <span class="block truncate text-[10px] text-muted-foreground">
                {{ cfg.package }}
              </span>
            </span>
          </button>
        </template>
        <div v-else class="px-2 py-1.5 text-xs text-muted-foreground">{{ t("menu.noBindableConfigs") }}</div>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openAddProject"
        >
          <FolderPlus class="size-3.5" /> {{ t("menu.addProjectAgent") }}
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> {{ t("menu.viewDetails") }}
        </button>
      </template>
    </div>

    <InspectorSheet />

    <Dialog v-model:open="importOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{{ t("import.title") }}</DialogTitle>
          <DialogDescription>{{ t("import.description") }}</DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div
            class="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs leading-relaxed text-muted-foreground"
          >
            <span class="font-medium text-foreground/80">{{ t("import.hintAddressLabel") }}</span>
            <span>{{ t("import.hintAddress") }}</span>
            <span class="font-medium text-foreground/80">{{ t("import.hintCommandLabel") }}</span>
            <span>
              {{ t("import.hintCommand") }}
              <code class="rounded bg-muted px-1 py-0.5 font-mono text-[11px] text-foreground">npx -y tavily-mcp</code>
            </span>
            <span class="font-medium text-foreground/80">{{ t("import.hintInferLabel") }}</span>
            <span>{{ t("import.hintInfer") }}</span>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("import.source") }}</label>
            <div class="flex gap-2">
              <Input
                v-model="importForm.source"
                class="flex-1"
                :placeholder="t('import.sourcePlaceholder')"
              />
              <Button type="button" variant="outline" size="sm" @click="pickLocalFolder">
                <FolderOpen class="size-3.5" /> {{ t("import.pickFolder") }}
              </Button>
            </div>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("import.name") }}</label>
            <Input v-model="importForm.name" :placeholder="t('import.namePlaceholder')" />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="importOpen = false">{{ t("import.cancel") }}</Button>
          <Button size="sm" :disabled="creatingImport" @click="submitImport">
            {{ creatingImport ? t("import.importing") : t("import.submit") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="createOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{{ t("config.title") }}</DialogTitle>
          <DialogDescription>{{ t("config.description", { package: createPackage }) }}</DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("config.name") }}</label>
            <Input v-model="createForm.name" :placeholder="t('config.namePlaceholder')" />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="createOpen = false">{{ t("config.cancel") }}</Button>
          <Button size="sm" :disabled="creatingConfig" @click="submitCreateConfig">
            {{ creatingConfig ? t("config.creating") : t("config.create") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="projectOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{{ t("project.title") }}</DialogTitle>
          <DialogDescription>{{ t("project.description") }}</DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("project.client") }}</label>
            <Select v-model="projectForm.client">
              <SelectTrigger class="w-full">
                <SelectValue :placeholder="t('project.clientPlaceholder')" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="claude-code">Claude Code</SelectItem>
                <SelectItem value="kimi-code">Kimi Code</SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("project.path") }}</label>
            <Input v-model="projectForm.project" :placeholder="t('project.pathPlaceholder')" />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="projectOpen = false">{{ t("project.cancel") }}</Button>
          <Button size="sm" :disabled="addingProject" @click="submitAddProject">
            {{ addingProject ? t("project.adding") : t("project.add") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Sheet v-model:open="settingsOpen">
      <SheetContent side="right" class="w-[420px] gap-0 p-0 sm:max-w-[420px]">
        <SheetHeader class="border-b border-border p-5">
          <div class="flex items-center gap-2">
            <SettingsIcon class="size-4" />
            <SheetTitle class="text-base">{{ t("settings.title") }}</SheetTitle>
          </div>
          <SheetDescription>{{ t("settings.description") }}</SheetDescription>
        </SheetHeader>
        <div class="flex-1 overflow-y-auto p-5">
          <div class="divide-y divide-border">
            <div class="flex items-center justify-between gap-3 pb-4">
              <div>
                <div class="text-sm font-medium">{{ t("settings.language") }}</div>
                <div class="text-xs text-muted-foreground">{{ t("settings.languageDescription") }}</div>
              </div>
              <Select :model-value="locale" @update:model-value="(value: any) => setLocale(value as Locale)">
                <SelectTrigger class="w-[140px]">
                  <SelectValue>{{ languageLabel }}</SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="zh">中文</SelectItem>
                  <SelectItem value="en">English</SelectItem>
                </SelectContent>
              </Select>
            </div>
            <div class="flex items-center justify-between gap-3 pt-4">
              <div>
                <div class="text-sm font-medium">{{ t("settings.theme") }}</div>
                <div class="text-xs text-muted-foreground">{{ t("settings.themeDescription") }}</div>
              </div>
              <Select :model-value="theme" @update:model-value="(value: any) => setTheme(value as Theme)">
                <SelectTrigger class="w-[140px]">
                  <SelectValue>{{ themeLabel }}</SelectValue>
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="system">{{ t("settings.themeSystem") }}</SelectItem>
                  <SelectItem value="dark">{{ t("settings.themeDark") }}</SelectItem>
                  <SelectItem value="light">{{ t("settings.themeLight") }}</SelectItem>
                </SelectContent>
              </Select>
            </div>
          </div>
        </div>
      </SheetContent>
    </Sheet>

    <Sheet v-model:open="helpOpen">
      <SheetContent side="right" class="w-[420px] gap-0 p-0 sm:max-w-[420px]">
        <SheetHeader class="border-b border-border p-5">
          <div class="flex items-center gap-2">
            <CircleHelp class="size-4" />
            <SheetTitle class="text-base">{{ t("help.title") }}</SheetTitle>
          </div>
          <SheetDescription>{{ t("help.description") }}</SheetDescription>
        </SheetHeader>
        <div class="flex-1 space-y-4 overflow-y-auto p-5 text-sm leading-relaxed text-muted-foreground">
          <p>
            {{ t("help.recommendBefore") }}<span class="rounded bg-muted px-1 py-0.5 font-medium text-foreground">{{ t("help.sourceAddress") }}</span>{{ t("help.recommendAfter") }}
          </p>
          <p>{{ t("help.mergeBefore") }}</p>
          <button
            type="button"
            class="flex w-full items-start gap-2 rounded-md border border-border bg-muted/40 px-3 py-2 text-left font-mono text-[11px] break-all text-foreground transition-colors hover:bg-accent"
            @click="openStoreFolder"
          >
            <FolderOpen class="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
            <span class="min-w-0 break-all">{{ storePath }}</span>
          </button>
          <p>{{ t("help.mergeAfter") }}</p>
        </div>
      </SheetContent>
    </Sheet>

    <Toaster position="top-right" :offset="{ top: 56, right: 16 }" />
  </div>
</template>

<style>
.vue-flow__node {
  border: none;
  background: transparent;
  padding: 0;
  width: auto;
}
.vue-flow__controls {
  margin: 24px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  background: transparent;
  border: none;
  box-shadow: none;
}
.vue-flow__controls-group {
  border: 1px solid var(--border);
  border-radius: 9999px;
  overflow: hidden;
  box-shadow: 0 6px 18px rgb(0 0 0 / 0.28);
}
.vue-flow__controls-help {
  width: 36px;
  height: 36px;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 9999px;
  background: var(--card);
  color: var(--foreground);
  box-shadow: 0 6px 18px rgb(0 0 0 / 0.28);
  cursor: var(--icedog-cursor-pointer);
  transition: background 120ms;
}
.vue-flow__controls-help:hover {
  background: var(--accent);
}
.vue-flow__controls-button {
  width: 36px;
  height: 36px;
  padding: 0;
  background: var(--card);
  border-bottom-color: var(--border);
  color: var(--foreground);
  cursor: var(--icedog-cursor-pointer);
}
.vue-flow__controls-button:last-child {
  border-bottom: none;
}
.vue-flow__controls-button:hover {
  background: var(--accent);
}
.vue-flow__controls-button[aria-disabled="true"] {
  opacity: 0.4;
  cursor: default;
}
.vue-flow__controls-button[aria-disabled="true"]:hover {
  background: var(--card);
}
:root,
.dark {
  --icedog-cursor-grab: url("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAADNklEQVR4AeyWP1LbQBTG165SCnrA3ICCDpiRL0APFLF7aKG0XULNTEo7DfRcwM4ANdwADQcAH4Cx8/1eJNlaC0tKhskkg0efdrXv3/ferp5Vd3/590ng36xAEAThysrKU4ypxmGgtd85TpUrQKCNjY3hzc1N4/HxsfHy8uI0D1mTrFWVRCkCcpxmXKvVhqenp253d9etr69bPOas1ev1b6pGpYoUEiA42SnLNOPDw0MLvL+/746Pj23O2sPDw5eqFSkkoIw7ZEeWScYWUbe7uzt3dXWl2a8rkaOLTZmKFBKQ65DsNLr5jHn2MS/HpkxFyhBI4/gZp4J44sv9iqiaX2PVdKhEILUqOfErIrNQyFwfSsCvSCZy/PChBOIYS4elBPQK5jWW6Pn52QF5jgBzsmUuVLpyCayurnZpKHt7e/3kICVedZBGvPtA8+/T6bS9tbUVab9HzKVnBMsSWiBA1mtrax01HlqsU7uVz9mlRtO+vb1tAs274/F49Pr6uik0mUPCIzQzzpllCCh4Q1n1aSI0E/QpLyOgGtJpEQiw5oN1kUkJ+XL/OUNAwgZBaCIE1lZY83l7e5PIucvLSyeCHXsocQuCwPw5/fCngTOjYXb5BOxwoTxPZHt729ZnZqVn1QhQPmU4uL6+tghkHFcj0r5aNdhjE5a46b8g3NnZMc37+3uq98Me5m4LFZhMJr3z8/NIMLWYBGejp+CbkDRBwU3lDznMZ2dnpklS8l28BQoQKVBTBDIkDg4OOqpOX44b5nHJTTqhdIeQR41/TG1rJN8DnuexUAGEUswloWz48nnS4ewSRMiQ0XNLsn78/WAfLQps3wwkhW8fuQRQGo/HGRI4EgF7E/SadtSkhgrEdyFfQIajoyNe4Ra9g9cYm7hh9fCHXx/vEkARI5hfXFwMcIRDHEOERkUgNSOXgJIjw5ayc3B1+HqSd1nLw1ICGEBCDuh+Sct1Oh+OVgshdBIQFJnaMmWnNTdl+25w7AoJoAREZEA11ILbqkhPQUbKMNKeuwQnJycDZOioG1prxnYZShPAiUjYSSYrAgi03JpGg9bbQld6C6cd+zxUIpDn4E/X/n8CRRX6CQAA///jS5liAAAABklEQVQDAFwYBV+jL5GcAAAAAElFTkSuQmCC") 13 11, grab;
  --icedog-cursor-grabbing: url("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAADkUlEQVR4AexVPUhbURS+CSkUpHjjoF3U6ObkcxQVkrEOCm4KpXFXcFKKQ8yog+0g7VRibar4BAoJEGFDIIZukoSFYqCmqFDpcHX7zvk0Ze8Z25wKS0J+e47755zv/O9c/+C6i//2gLaFWhX4N+sgNY6Gg6HM4ANFIGM1jr+lCOlpQqAnAmZiLD7+/szW1tb0dvbW1UoFCK00bcNId8BiqKgaCuCjAKYHOSZ/f39CJMxaS6XU3Nzc8Lf19cndjqdVvC9RIyqCaIIY1WMAgKBQGJ5eVmNj48rJmPWzs5OPtTU1JSyLEvsnp4eeTKG4iBCBYPBj6aKGAWANUpCPCXhwsICTcHR0ZE6Pz8Xm41b0MjIiLq5uXluqkgrAsgtYMLd3V2x/Rr6HUEdHR0S4q4IqvlGOl2NrwCt9RJK94twxYoJkp9XV1eKoE2IA43bxqtUzLIsms70eRamR4DWeml0dPTdyclJCIsqdH19LQROY9v2/NDQUAX48fDw8Bb9XyzLUhZAG6gC8kdFqk5FWAnpbGg8AvAVib29PTU4OCihoVBInk5zd3f3GQgDLyqVynuIjJfL5VgZoI3xX7lOuB5gp5xxjz09AhConflbXV1Vk5OT6Gr+h5AswSiIeJVKpWKHh4cx2HH2NYOfgOr9/b2MOTg4UPl8XlWrVQE6bcD4pxhCax1R9b9S/atSfgK+nZ6eSlxt3tLd3d02wLn9II7Wm4izhWu7xywA81Y4Pj6WFGNjYwrvecx3EHgG/DkEJKJ5g4Mo2tvbK0EXFxfkysmLq/FUACs75wiYnZ1VIEj4lNJF4W9iDJMnVlZWJICc4DZXAHO3g+1TYsk4BTxSUQWe6549LMw+DZNzDMfSTS5ykpvvbngqQCf2emxzc/OSe5h3QAE3Hi+krq6ubZIDjYuLwxT644xhLC4vuT/IwW1JTglqaHwFQGmpWCx+4l4mAStBQlxK8YmJiQy+Tq5lnJS8egXDw8M2fNuMgeC65IhPkrMht7z6CqAHe3gNCyc5MzNzub6+Lkcp55NC4OPVWwcmpY8xHM+y83TE3CcRv8Y+PzwqgMEceHZ29hoCSqwGSTGXdHnAStGHWMXEKHuWZSeHJ9jV0VQA41C6LLbfAE+2xcXFJIRkMc8lQLnBpNPT0zsbGxtJHMvzGBPjWHI0g1GAM5hk/BoSAwNAoBHwzwNriN1xxpmeLQswET3V//8LMFXmNwAAAP//X1JWJAAAAAZJREFUAwBBuuJQWiDvagAAAABJRU5ErkJggg==") 13 11, grabbing;
  --icedog-cursor-pointer: url("data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAACWUlEQVR4AeyVMZIBQRSGHydocmrcYHKCcQE5gl25mJAJieUrUmIXMFXI3WAHOU7A/n9vTZVa2vZMzdRuQHmYntb/1/97/SYvf/x6AfxfB5RSXqFQuCI+i8XiMKtSMTqQy+U+FouFbLdbp1qtDgiilHIk5ZcRADpOrVaTcrksk8lE+v2+A6hl2m48AwDD95sQAMjEDSsA13Vlv99n4oYVAMUbjYaMRiMNkaYbVgBMxG63qwAgSNsNa4Dz+RyeTqf64XDw03TDGoAuMI7H4zBNN2IDECJNNxIBEAJNybterwMWKGpDTLWhlPI43xSxAdiIsOg7mpLulEiJMNAx9QmhUNQ30EnZvD44ZgprAIg6aMfLUqk0aLfbXNS2LYcmcY5bA3DHOP8ed9rr9fRu5/M515D1ei1w5i5wWkKkydeTDB/WAHgeeADQy9DiZrOphTnAawbE6jiquZuooGADzjGFFQByKa1WS6/BguMPArAAuXuK8zqfz7/xXpywAuBTkWKwVLfjSJTj4/FY6xEADjyteD3xx4cVAMW73a5sNpspasGPcs9aIAyDLgDIQbHGgngGEMxmM/0UdF1XVqtVB8etc7lcphTkRijKuAUC4ID3bMMIADt97JoPH1ZyHcU05aL4DuFIQAiKoziFTvAer/FtezwxVcQIAKEA1cyqvqtkwkW5h+36SAJKACxw4GnVa9WbDyPAzZxHP0M4EEYp4slAmkLUiM80PfqDaSwRANxhWjrYcUhhuOHDrQrEhyYh03giAC4GCKaoklSYazASA/DPacQLIHMHfkvTFwAAAP//xas9iQAAAAZJREFUAwCBbWlQfNxjWQAAAABJRU5ErkJggg==") 8 6, pointer;
}
.is-connecting,
.is-connecting *,
.is-connecting .vue-flow__pane::before {
  cursor: var(--icedog-cursor-grabbing) !important;
}
.is-pan-pressed .vue-flow__pane,
.is-pan-pressed .vue-flow__pane::before {
  cursor: var(--icedog-cursor-grabbing) !important;
}
.vue-flow__pane,
.vue-flow__pane::before {
  cursor: var(--icedog-cursor-grab);
}
.vue-flow__pane.dragging::before {
  cursor: var(--icedog-cursor-grabbing);
}
.vue-flow__node,
.vue-flow__node.selectable,
.vue-flow__node.draggable {
  cursor: default;
}
.vue-flow__node .vue-flow__handle:not(.icedog-tail-handle) {
  cursor: default;
}
.vue-flow__minimap,
.vue-flow__minimap * {
  cursor: var(--icedog-cursor-pointer);
}
.vue-flow__edge.cursor-pointer {
  cursor: var(--icedog-cursor-pointer);
}
.vue-flow__handle.icedog-tail-handle {
  width: 20px;
  height: 20px;
  border: none;
  background: transparent;
  cursor: var(--icedog-cursor-grab);
}
.vue-flow__handle.icedog-tail-handle::after {
  content: "";
  position: absolute;
  inset: 4px;
  border-radius: 9999px;
  border: 2px solid var(--background);
  background: var(--muted-foreground);
  transition: inset 120ms ease, background-color 120ms ease;
}
.vue-flow__handle.icedog-tail-handle:hover::after,
.vue-flow__handle.icedog-tail-handle.connectingfrom::after {
  inset: 2px;
  background: var(--foreground);
}
.icedog-node {
  transition: border-color 150ms ease, box-shadow 150ms ease;
}
.icedog-node:hover:not(.ring-2),
.icedog-node.is-action-active:not(.ring-2) {
  border-color: color-mix(in oklab, var(--foreground) 30%, var(--border));
  box-shadow:
    0 0 0 1px color-mix(in oklab, var(--foreground) 12%, transparent),
    0 0 16px color-mix(in oklab, var(--foreground) 14%, transparent);
}
.vue-flow__handle.icedog-tail-handle:hover {
  cursor: var(--icedog-cursor-grab);
}
.vue-flow__controls-button svg,
.vue-flow__controls-help svg {
  width: 16px;
  height: 16px;
  max-width: 16px;
  max-height: 16px;
  fill: none;
  stroke: currentColor;
}
.vue-flow__minimap {
  margin: 24px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
}
</style>
