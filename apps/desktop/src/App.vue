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
  runDoctor,
  setConfigEnabled,
} from "@/api";
import { useGraphStore } from "@/stores/graph";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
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
import { Toaster } from "@/components/ui/sonner";
import InspectorSheet from "@/components/InspectorSheet.vue";
import HintTooltip from "@/components/HintTooltip.vue";
import PackageNode from "@/components/nodes/PackageNode.vue";
import ConfigNode from "@/components/nodes/ConfigNode.vue";
import AgentNode from "@/components/nodes/AgentNode.vue";

const store = useGraphStore();
const { nodes, edges } = storeToRefs(store);
const appWindow = getCurrentWindow();
const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;

const importOpen = ref(false);
const importForm = ref({ source: "", name: "" });
const creatingImport = ref(false);

const createOpen = ref(false);
const createForm = ref({ name: "", package: "" });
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
    return {
      label: `绑定配置 ${source.item.name} 到 ${target.item.label}`,
      run: async () => {
        const ok = await store.runAction(
          () => bindAgentConfig(target.item.id.replace("agent:", ""), source.item.name),
          "已绑定",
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
    toast.error(err instanceof Error ? err.message : String(err));
  }
}

async function toggleMaximizeWindow() {
  try {
    await appWindow.toggleMaximize();
    isMaximized.value = await appWindow.isMaximized();
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
  }
}

async function closeWindow() {
  try {
    await appWindow.close();
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
  }
}

function onHeaderDblClick(event: MouseEvent) {
  const target = event.target as Element | null;
  if (target?.closest("button, input, select, textarea")) return;
  void toggleMaximizeWindow();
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

function openCreateConfig(pkg?: string) {
  closeMenus();
  const packageName = pkg ?? store.snapshot?.packages[0]?.name ?? "";
  createForm.value = { name: "", package: packageName };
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

async function pickLocalFolder() {
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "选择 skill 或 MCP 包目录",
    });
    if (typeof selected === "string") {
      importForm.value.source = selected;
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
  }
}

async function submitImport() {
  if (!importForm.value.source.trim()) {
    toast.error("请输入地址，或选择一个本地文件夹");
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
                h("span", "相关 skill 已经导入到"),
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
      toast.success(outcome.updated ? "包已更新" : "包已导入");
    }
    importOpen.value = false;
    importForm.value = { source: "", name: "" };
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(err instanceof Error ? err.message : String(err));
  } finally {
    creatingImport.value = false;
  }
}

async function submitCreateConfig() {
  const { name, package: pkg } = createForm.value;
  if (!name.trim() || !pkg) {
    toast.error("请填写配置名并选择包");
    return;
  }
  creatingConfig.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "config", ...pointerWorld.value });
    }
    const ok = await store.runAction(
      () => createConfig(name.trim(), pkg),
      "配置已创建",
    );
    if (!ok) store.setPendingAnchor(null);
    if (ok) createOpen.value = false;
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(err instanceof Error ? err.message : String(err));
  } finally {
    creatingConfig.value = false;
  }
}

async function submitAddProject() {
  const { client, project } = projectForm.value;
  if (!project.trim()) {
    toast.error("请输入项目目录路径");
    return;
  }
  addingProject.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "agent", ...pointerWorld.value });
    }
    const ok = await store.runAction(
      () => addProjectAgent(client, project.trim()),
      "项目 Agent 已添加",
    );
    if (!ok) store.setPendingAnchor(null);
    if (ok) {
      projectOpen.value = false;
      projectForm.value = { client: "claude-code", project: "" };
    }
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(err instanceof Error ? err.message : String(err));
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
    !data.item.enabled ? `已启用配置 ${data.item.name}` : `已停用配置 ${data.item.name}`,
  );
}

async function menuBindAgent(agentId: string) {
  const data = actionNodeData.value;
  if (!data || data.kind !== "config") return;
  closeMenus();
  await store.runAction(() => bindAgentConfig(agentId, data.item.name), "已绑定");
}

async function menuBindConfig(configName: string) {
  const data = actionNodeData.value;
  if (!data || data.kind !== "agent") return;
  closeMenus();
  await store.runAction(
    () => bindAgentConfig(data.item.id.replace("agent:", ""), configName),
    "已绑定",
  );
}

async function applyEverything() {
  applying.value = true;
  try {
    const report = await applyAll();
    await store.refresh();
    if (report.errors.length > 0) {
      toast.error(`应用完成，但有 ${report.errors.length} 个错误`);
      for (const err of report.errors.slice(0, 3)) toast.error(err);
    } else if (report.changed.length > 0) {
      toast.success(`已应用 ${report.changed.length} 项变更`);
    } else {
      toast.info("所有 Agent 已是最新状态");
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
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
      toast.error(report.errors[0]);
    } else if (report.changed.length > 0) {
      toast.success(`已修复 ${report.changed.length} 项`);
    } else if (report.diagnostics.length === 0) {
      toast.success("未发现配置漂移或冲突");
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
  }
}
</script>

<template>
  <div class="flex h-screen flex-col bg-background text-foreground">
    <header
      class="flex h-11 select-none items-center justify-between gap-3 border-b border-border pl-4 pr-0"
      data-tauri-drag-region
      @dblclick="onHeaderDblClick"
    >
      <div class="pointer-events-none flex min-w-0 items-center gap-2.5">
        <span class="text-sm font-semibold tracking-tight">icedog</span>
        <Badge variant="secondary">本地控制台</Badge>
        <HintTooltip v-if="store.stateDir" :content="store.stateDir" side="bottom">
          <span
            class="pointer-events-auto hidden truncate font-mono text-[11px] text-muted-foreground xl:inline"
          >
            {{ store.stateDir }}
          </span>
        </HintTooltip>
      </div>
      <div class="flex h-full items-center gap-2">
        <div class="flex items-center gap-1.5">
          <Button variant="ghost" size="sm" :disabled="store.loading" @click="store.refresh()">
            <RefreshCw class="size-3.5" :class="store.loading && 'animate-spin'" />
            刷新
          </Button>
          <Button variant="ghost" size="sm" @click="checkDoctor">
            <Stethoscope class="size-3.5" /> 体检
          </Button>
          <Button size="sm" :disabled="applying" @click="applyEverything">
            <Play class="size-3.5" /> 应用
          </Button>
        </div>
        <div class="flex h-full items-stretch">
          <HintTooltip content="最小化" side="bottom">
            <button
              type="button"
              aria-label="最小化"
              class="flex h-11 w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="minimizeWindow"
            >
              <Minus class="size-4" />
            </button>
          </HintTooltip>
          <HintTooltip :content="isMaximized ? '还原' : '最大化'" side="bottom">
            <button
              type="button"
              :aria-label="isMaximized ? '还原' : '最大化'"
              class="flex h-11 w-11 items-center justify-center text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="toggleMaximizeWindow"
            >
              <Copy v-if="isMaximized" class="size-3.5" />
              <Square v-else class="size-3.5" />
            </button>
          </HintTooltip>
          <HintTooltip content="关闭" side="bottom">
            <button
              type="button"
              aria-label="关闭"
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
        @node-click="(e) => store.selectNode(e.node.id)"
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
        <Background />
        <Panel position="bottom-left" class="vue-flow__controls">
          <HintTooltip content="放大" side="right">
            <button
              type="button"
              aria-label="放大"
              class="vue-flow__controls-button"
              :aria-disabled="store.viewport.zoom >= 2"
              @click="zoomInCanvas"
            >
              <Plus />
            </button>
          </HintTooltip>
          <HintTooltip content="缩小" side="right">
            <button
              type="button"
              aria-label="缩小"
              class="vue-flow__controls-button"
              :aria-disabled="store.viewport.zoom <= 0.25"
              @click="zoomOutCanvas"
            >
              <Minus />
            </button>
          </HintTooltip>
          <HintTooltip content="全览" side="right">
            <button
              type="button"
              aria-label="全览"
              class="vue-flow__controls-button"
              @click="fitCanvasView"
            >
              <Scan />
            </button>
          </HintTooltip>
        </Panel>
        <MiniMap pannable zoomable aria-label="" />
      </VueFlow>

      <div
        v-if="store.snapshot && store.snapshot.packages.length === 0"
        class="pointer-events-none absolute inset-0 flex items-center justify-center bg-muted/40"
      >
        <div class="text-base font-medium text-foreground/85">右击空白处添加包</div>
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
        <Plus class="size-3.5" /> 添加包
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
        {{ actionNodeData.kind }} · {{ actionNode?.id }}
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
          <Plus class="size-3.5" /> 新建配置
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> 查看详情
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
          {{ actionNodeData.item.enabled ? "停用配置" : "启用配置" }}
        </button>

        <template v-if="configBindableAgents.length > 0">
          <div class="my-1 h-px bg-border" />
          <div class="px-2 py-1 text-[11px] text-muted-foreground">绑定到 Agent</div>
          <button
            v-for="agent in configBindableAgents"
            :key="agent.id"
            type="button"
            class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
            @click="menuBindAgent(agent.id.replace('agent:', ''))"
          >
            <Link2 class="size-3.5 shrink-0" />
            <span class="truncate">{{ agent.label }}</span>
          </button>
        </template>

        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openAddProject"
        >
          <FolderPlus class="size-3.5" /> 添加项目 Agent…
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> 打开配置面板
        </button>
      </template>

      <!-- Agent -->
      <template v-else-if="actionNodeData.kind === 'agent'">
        <template v-if="agentBindableConfigs.length > 0">
          <div class="px-2 py-1 text-[11px] text-muted-foreground">绑定配置</div>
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
        <div v-else class="px-2 py-1.5 text-xs text-muted-foreground">暂无可绑定的配置</div>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openAddProject"
        >
          <FolderPlus class="size-3.5" /> 添加项目 Agent…
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> 查看详情
        </button>
      </template>
    </div>

    <InspectorSheet />

    <Dialog v-model:open="importOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>添加包</DialogTitle>
          <DialogDescription>
            从本地目录或 GitHub / git 仓库导入 skill（含 SKILL.md）或 MCP（含 mcp.toml）包；通过 ../ 互相引用的同级 skill 会自动收进同一个包。远程来源默认安装最新版本，重复导入同一包名会更新现有安装。
          </DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">来源地址</label>
            <div class="flex gap-2">
              <Input
                v-model="importForm.source"
                class="flex-1"
                placeholder="输入本地目录、owner/repo 或 GitHub 链接"
              />
              <Button type="button" variant="outline" size="sm" @click="pickLocalFolder">
                <FolderOpen class="size-3.5" /> 选择文件夹
              </Button>
            </div>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">包名（可选）</label>
            <Input v-model="importForm.name" placeholder="默认取目录名、公共前缀或仓库名" />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="importOpen = false">取消</Button>
          <Button size="sm" :disabled="creatingImport" @click="submitImport">
            {{ creatingImport ? "导入中…" : "导入" }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="createOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>新建原子配置</DialogTitle>
          <DialogDescription>
            一个配置只对应一个包，可启用或停用，并可绑定到多个 Agent。
          </DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">配置名</label>
            <Input v-model="createForm.name" placeholder="例如 ponytail-default" />
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">包</label>
            <Select v-model="createForm.package">
              <SelectTrigger class="w-full">
                <SelectValue placeholder="选择包" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="pkg in store.snapshot?.packages ?? []"
                  :key="pkg.id"
                  :value="pkg.name"
                >
                  {{ pkg.name }} ({{ pkg.kind }})
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="createOpen = false">取消</Button>
          <Button size="sm" :disabled="creatingConfig" @click="submitCreateConfig">
            {{ creatingConfig ? "创建中…" : "创建" }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="projectOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>添加项目 Agent</DialogTitle>
          <DialogDescription>
            为某个项目内的客户端添加 Agent 节点，之后可绑定原子配置。
          </DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">客户端</label>
            <Select v-model="projectForm.client">
              <SelectTrigger class="w-full">
                <SelectValue placeholder="选择客户端" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="claude-code">Claude Code</SelectItem>
                <SelectItem value="kimi-code">Kimi Code</SelectItem>
              </SelectContent>
            </Select>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">项目目录</label>
            <Input v-model="projectForm.project" placeholder="D:\\work\\my-project" />
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="projectOpen = false">取消</Button>
          <Button size="sm" :disabled="addingProject" @click="submitAddProject">
            {{ addingProject ? "添加中…" : "添加" }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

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
  border: 1px solid var(--border);
  border-radius: 9999px;
  overflow: hidden;
  box-shadow: 0 6px 18px rgb(0 0 0 / 0.28);
}
.vue-flow__controls-button {
  width: 36px;
  height: 36px;
  padding: 0;
  background: var(--card);
  border-bottom-color: var(--border);
  color: var(--foreground);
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
.is-connecting,
.is-connecting *,
.is-connecting .vue-flow__pane::before {
  cursor: grabbing !important;
}
.is-pan-pressed .vue-flow__pane,
.is-pan-pressed .vue-flow__pane::before {
  cursor: grabbing !important;
}
.vue-flow__pane,
.vue-flow__pane::before {
  cursor: grab;
}
.vue-flow__pane.dragging::before {
  cursor: grabbing;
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
  cursor: pointer;
}
.vue-flow__handle.icedog-tail-handle {
  width: 20px;
  height: 20px;
  border: none;
  background: transparent;
  cursor: grab;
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
  cursor: grab;
}
.vue-flow__controls-button svg {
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
