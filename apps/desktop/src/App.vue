<script setup lang="ts">
import { computed, defineComponent, h, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { storeToRefs } from "pinia";
import { useWindowSize } from "@vueuse/core";
import { toast } from "vue-sonner";
import {
  VueFlow,
  Background,
  MiniMap,
  Panel,
} from "@xyflow/vue";
import "@xyflow/vue/style.css";
import {
  BotMessageSquare,
  ChevronDown,
  CircleHelp,
  Copy,
  Eye,
  FolderOpen,
  FolderPlus,
  Link2,
  LayoutGrid,
  Minus,
  Play,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  Scan,
  ScrollText,
  Settings as SettingsIcon,
  Stethoscope,
  X,
} from "@lucide/vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import {
  applyAll,
  bindAgentConfig,
  connectConfigToProject,
  createConfig,
  importPackage,
  openStateDir,
  openStoreDir,
  prepareUninstall,
  readLogs,
  refreshAgents,
  registerSelfMcp,
  restoreAll,
  runDoctor,
  selfMcpCommand,
  selfMcpStatus,
  type DoctorReport,
  type SelfMcpStatus,
} from "@/api";
import { useGraphStore } from "@/stores/graph";
import { agentDisplayLabel, localizeError, openFolderLabel, t } from "@/lib/i18n";
import { isMac, nativeWindow, platform, shellArgument, shortcut } from "@/lib/platform";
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
import logoUrl from "@/assets/logo.webp";
import PackageNode from "@/components/nodes/PackageNode.vue";
import ConfigNode from "@/components/nodes/ConfigNode.vue";
import AgentNode from "@/components/nodes/AgentNode.vue";
import AgentLogo from "@/components/AgentLogo.vue";

const store = useGraphStore();
// Keep the overview clear of project nodes at the default 1280 × 800 size.
const { height: windowHeight } = useWindowSize();
const minimapWidth = computed(() => Math.min(200, Math.round(windowHeight.value * 0.18)));
const fitOptions = computed(() => ({
  padding: { left: "88px", right: `${minimapWidth.value + 40}px`, y: "5%" },
} as const));
const stateDirLabel = computed(() => store.stateDir || t("status.unavailable"));
const stateDirDetails = computed(() => {
  const info = store.stateInfo;
  const details = [];
  if (typeof info?.debug === "boolean") {
    details.push(t(info.debug ? "settings.development" : "settings.release"));
  }
  if (typeof info?.overridden === "boolean") {
    details.push(info.overridden ? "ICYDOG_HOME" : t("settings.defaultDirectory"));
  }
  return details.join(" · ");
});
const { nodes, edges } = storeToRefs(store);
const appWindow = getCurrentWindow();
const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;
let unlistenState: (() => void) | null = null;
let unlistenOpenAgent: (() => void) | null = null;

const settingsOpen = ref(false);
const helpOpen = ref(false);
const logsOpen = ref(false);
const logsLoading = ref(false);
const logLines = ref<string[]>([]);
const logEntries = computed(() =>
  logLines.value.map((line) => {
    const match = /^(\d{4}-\d{2}-\d{2}T\S+)(.*)$/.exec(line);
    if (!match) return { time: "", rest: line };
    const d = new Date(match[1]);
    if (Number.isNaN(d.getTime())) return { time: "", rest: line };
    const pad = (n: number) => String(n).padStart(2, "0");
    const time = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
    return { time, rest: match[2] };
  }),
);
const mcpStatuses = ref<SelfMcpStatus[]>([]);
const executable = ref("");
const mcpCommand = computed(() => executable.value || (
  isMac.value ? "/Applications/icydog.app/Contents/MacOS/icydog-desktop" : "icydog-desktop.exe"
));
async function loadExecutable() {
  const os = platform.value;
  const value = await selfMcpCommand().catch(() => "");
  if (os === platform.value) executable.value = value || "";
}

type HelpBlock =
  | { kind: "p"; text: string }
  | { kind: "prompt"; text: string }
  | { kind: "code"; label?: string; text: string }
  | { kind: "list"; items: { text: string; code?: string }[] }
  | { kind: "kv"; label: string; items: { name: string; desc: string }[]; collapsible?: boolean }
  | { kind: "store" };

const helpSections = computed<{ id: string; title: string; group?: string; blocks: HelpBlock[] }[]>(() => [
  {
    id: "install",
    title: t("help.installTitle"),
    blocks: [
      { kind: "p", text: t("help.install1") },
      {
        kind: "code",
        label: t("help.installLabel"),
        text: JSON.stringify({ icydog: { command: mcpCommand.value, args: ["mcp"] } }, null, 2),
      },
      { kind: "p", text: t("help.install2") },
      { kind: "p", text: t(isMac.value ? "help.windowMac" : "help.window") },
      {
        kind: "kv",
        label: t("help.shortcuts"),
        items: [
          { name: shortcut("O"), desc: t("canvas.addPackage") },
          { name: shortcut(","), desc: t("actions.settings") },
          { name: shortcut("/"), desc: t("actions.help") },
          { name: shortcut("+"), desc: t("tooltip.zoomIn") },
          { name: shortcut("−"), desc: t("tooltip.zoomOut") },
          { name: shortcut("0"), desc: t("tooltip.fitView") },
        ],
      },
    ],
  },
  {
    id: "organize",
    title: t("help.organizeTitle"),
    blocks: [
      { kind: "p", text: t("help.organize1") },
      { kind: "prompt", text: t("help.organizePrompt") },
      { kind: "p", text: t("help.organize2") },
    ],
  },
  {
    id: "add",
    title: t("help.addTitle"),
    blocks: [
      { kind: "p", text: t(isMac.value ? "help.add1Mac" : "help.add1", { shortcut: shortcut("O") }) },
      {
        kind: "list",
        items: [
          { text: t("help.addRepo"), code: t("help.addRepoCode") },
          { text: t("help.addCommand"), code: t("help.addCommandCode") },
          { text: t("help.addFolder") },
        ],
      },
      { kind: "p", text: t("help.add2") },
      { kind: "p", text: t("help.add3") },
      { kind: "p", text: t("project.activationHint") },
    ],
  },
  {
    id: "skill",
    title: t("help.skillTitle"),
    group: t("help.hostTitle"),
    blocks: [
      { kind: "p", text: t(isMac.value ? "help.skill1Mac" : "help.skill1") },
      { kind: "code", text: t("help.skillPaths") },
      { kind: "p", text: t("help.skill2") },
    ],
  },
  {
    id: "mcp",
    title: t("help.mcpTitle"),
    blocks: [
      { kind: "p", text: t("help.mcp1") },
      { kind: "code", text: t("help.mcpPaths") },
      { kind: "p", text: t("help.mcp2") },
    ],
  },
  {
    id: "storage",
    title: t("help.storageTitle"),
    blocks: [
      { kind: "code", text: t("help.storageTree") },
      { kind: "code", label: t("help.storageDirs"), text: stateDirLabel.value },
      { kind: "store" },
      { kind: "p", text: t("help.storage3") },
    ],
  },
  {
    id: "invoke",
    title: t("help.invokeTitle"),
    blocks: [
      { kind: "p", text: t("help.invoke1") },
      {
        kind: "code",
        label: isMac.value ? "zsh" : "PowerShell",
        text: t("help.invokeCommands", {
          command: (isMac.value ? "" : "& ") + shellArgument(mcpCommand.value),
        }),
      },
      {
        kind: "kv",
        label: t("help.invokeToolsLabel"),
        collapsible: true,
        items: [
          { name: "get_status", desc: t("help.mcpGetStatus") },
          { name: "refresh", desc: t("help.mcpRefresh") },
          { name: "import_package", desc: t("help.mcpImportPackage") },
          { name: "create_config", desc: t("help.mcpCreateConfig") },
          { name: "set_config_enabled", desc: t("help.mcpSetConfigEnabled") },
          { name: "bind_config", desc: t("help.mcpBindConfig") },
          { name: "unbind_config", desc: t("help.mcpUnbindConfig") },
          { name: "connect_config_to_project", desc: t("help.mcpConnectConfigToProject") },
          { name: "delete_config", desc: t("help.mcpDeleteConfig") },
          { name: "delete_package", desc: t("help.mcpDeletePackage") },
          { name: "apply", desc: t("help.mcpApply") },
          { name: "doctor", desc: t("help.mcpDoctor") },
        ],
      },
      {
        kind: "kv",
        label: t("help.invokeCliLabel"),
        collapsible: true,
        items: [
          { name: "icydog add <source>", desc: t("help.cliAdd") },
          { name: "icydog package list | delete", desc: t("help.cliPackage") },
          { name: "icydog config create | enable | disable", desc: t("help.cliConfig1") },
          { name: "icydog config rename | skill | delete", desc: t("help.cliConfig2") },
          { name: "icydog agent list | add | bind | unbind", desc: t("help.cliAgent") },
          { name: "icydog agent delete", desc: t("help.cliAgentDelete") },
          { name: "icydog apply", desc: t("help.cliApply") },
          { name: "icydog status", desc: t("help.cliStatus") },
          { name: "icydog doctor", desc: t("help.cliDoctor") },
          { name: "icydog refresh", desc: t("help.cliRefresh") },
          { name: "icydog ui", desc: t("help.cliUi") },
          { name: "icydog mcp", desc: t("help.cliMcp") },
        ],
      },
    ],
  },
]);
const mcpLoading = ref(false);
const restoreConfirmOpen = ref(false);
const restoring = ref(false);
const uninstallConfirmOpen = ref(false);
const preparingUninstall = ref(false);
const uninstallError = ref("");
const uninstallSteps = computed(() =>
  t(isMac.value ? "settings.uninstallMac" : "settings.uninstallWindows"),
);
const expandedMcpGuide = ref<string | null>(null);
const storePath = computed(() => {
  const dir = store.stateDir;
  if (!dir) return t("status.unavailable");
  const sep = isMac.value ? "/" : "\\";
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
const projectForm = ref({ project: "" });
const projectTargetConfig = ref<string | null>(null);
const addingProject = ref(false);
const agentConnectOpen = ref(false);
const agentConnectConfig = ref<string | null>(null);
const agentConnectTarget = ref("");
const connectingAgent = ref(false);
const refreshingAgents = ref(false);

const applying = ref(false);
const flowRef = ref<any>(null);
// Measure fresh nodes after Vue commits the DOM. Letting the first
// ResizeObserver callback initialize them can cause a re-observation loop.
watch(
  () => nodes.value.filter((node) => !node.measured?.width).map((node) => node.id),
  (ids) => {
    if (ids.length) void nextTick(() => flowRef.value?.updateNodeInternals(ids));
  },
  { flush: "post" },
);
const connecting = ref(false);
const connectingNodeId = ref<string | null>(null);
const panPressed = ref(false);
const canvasRef = ref<HTMLElement | null>(null);
const hoveredNodeId = ref<string | null>(null);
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

const agentConnectCandidates = computed(() => {
  const configName = agentConnectConfig.value;
  if (!configName || !store.snapshot) return [];
  const cfg = store.snapshot.configs.find((c) => c.name === configName);
  if (!cfg) return [];
  return store.snapshot.agents.filter((agent) => {
    if (agent.scope !== "global") return false;
    if (agent.configs.includes(configName)) return false;
    return !agent.configs.some((cfgName) => {
      const bound = store.snapshot?.configs.find((c) => c.name === cfgName);
      return bound?.package === cfg.package;
    });
  });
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
          { agentId: target.item.id },
        );
        if (ok) closeMenus();
      },
    };
  }
  return null;
});

function hoverNode(id: string | null) {
  hoveredNodeId.value = id;
}

function syncEdgeHighlight() {
  const root = canvasRef.value;
  if (!root) return;
  const id = hoveredNodeId.value;
  const connected = new Set(
    id === null
      ? []
      : edges.value.filter((e) => e.source === id || e.target === id).map((e) => e.id),
  );
  root.querySelectorAll<SVGElement>(".vue-flow__edge.icydog-edge").forEach((el) => {
    el.classList.toggle("icydog-edge-active", connected.has(el.dataset.id ?? ""));
  });
}

watch([hoveredNodeId, edges], syncEdgeHighlight, { flush: "post" });

let queuedRefresh = false;
async function handleStateChanged() {
  queuedRefresh = store.busy || store.loading;
  if (!queuedRefresh && await store.refresh()) fitCanvasView();
}

watch(() => store.busy || store.loading, (blocked) => {
  if (!blocked && queuedRefresh) void handleStateChanged();
});

onMounted(async () => {
  void loadExecutable();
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
    // 外部进程（CLI / icydog mcp）改动 state.toml 后重新拉取快照；结构变化会重排并适配视口。
    unlistenState = await listen("state-changed", handleStateChanged);
    unlistenOpenAgent = await listen<string>("open-agent", (event) => {
      focusAgentNode(event.payload);
    });
  } catch {
    // ignore when not running inside Tauri
  }
  await store.init();
});

// Preview IPC returns platform-specific paths, including those in graph nodes.
// In a native window the selected platform never changes.
watch(platform, () => {
  executable.value = "";
  void loadExecutable();
  void store.init();
  if (settingsOpen.value) void loadSelfMcpStatus();
  if (logsOpen.value) void loadLogs();
});

onBeforeUnmount(() => {
  window.removeEventListener("pointerdown", closeMenus);
  window.removeEventListener("pointerup", stopConnecting);
  window.removeEventListener("keydown", onKeydown);
  unlistenResize?.();
  unlistenState?.();
  unlistenOpenAgent?.();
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
  if (event.defaultPrevented || event.isComposing || event.altKey) return;
  if (isMac.value ? !event.metaKey || event.ctrlKey : !event.ctrlKey || event.metaKey) return;
  if (event.shiftKey && event.key !== "+") return;
  if (event.target instanceof Element && event.target.closest("input, textarea, select, [contenteditable]")) return;
  if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
  switch (event.key.toLowerCase()) {
    case "o":
      pointerWorld.value = null;
      openImportDialog();
      break;
    case ",":
      settingsOpen.value = true;
      break;
    case "/":
      helpOpen.value = true;
      break;
    case "+":
    case "=":
      zoomInCanvas();
      break;
    case "-":
      zoomOutCanvas();
      break;
    case "0":
      fitCanvasView();
      break;
    default:
      return;
  }
  closeMenus();
  event.preventDefault();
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
  void nextTick(() => flowRef.value?.fitView(fitOptions.value));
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

function onNodeContextMenu({ event, node }: { event: Event; node: { id: string } }) {
  if (!(event instanceof MouseEvent)) return;
  event.preventDefault();
  event.stopPropagation();
  const { clientX: x, clientY: y } = event;
  canvasMenu.value = null;
  pointerWorld.value = toWorldPosition(x, y);
  actionMenu.value = { x, y, nodeId: node.id };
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
  if (event.button !== 0 || (isMac.value && event.ctrlKey)) return;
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

function openConnectProject(configName: string) {
  closeMenus();
  projectTargetConfig.value = configName;
  projectForm.value = { project: "" };
  projectOpen.value = true;
}

function openNodePanel() {
  if (!actionMenu.value) return;
  store.selectNode(actionMenu.value.nodeId);
  closeMenus();
}

function focusAgentNode(nodeId: string) {
  const node = store.nodes.find((n) => n.id === nodeId);
  if (!node) return;
  store.selectNode(nodeId);
  flowRef.value?.setCenter?.(
    node.position.x + 112,
    node.position.y + 39,
    { zoom: Math.max(store.viewport.zoom, 1), duration: 300 },
  );
}

function onNodeClick(payload: { event: Event; node: { id: string } }) {
  const target = payload.event.target as HTMLElement | null;
  if (target?.closest(".icydog-tail-handle")) return;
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
  if (creatingImport.value || !store.beginAction(t("import.importing"))) return;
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
    } else if (!outcome.snapshot.applyErrors?.length) {
      toast.success(t(outcome.updated ? "import.updated" : "import.imported"), {
        description: outcome.updated ? undefined : t("import.nextStep"),
      });
    }
    importOpen.value = false;
    importForm.value = { source: "", name: "" };
  } catch (err) {
    store.setPendingAnchor(null);
    toast.error(localizeError(err));
  } finally {
    creatingImport.value = false;
    store.endAction();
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

async function pickProjectFolder() {
  try {
    const selected = await open({
      directory: true,
      multiple: false,
      title: t("project.pickFolderTitle"),
    });
    if (typeof selected === "string") {
      projectForm.value.project = selected;
    }
  } catch (err) {
    toast.error(localizeError(err));
  }
}

async function submitAddProject() {
  const { project } = projectForm.value;
  const targetConfig = projectTargetConfig.value;
  if (!project.trim() || !targetConfig) {
    toast.error(t("project.required"));
    return;
  }
  addingProject.value = true;
  try {
    if (pointerWorld.value) {
      store.setPendingAnchor({ kind: "agent", ...pointerWorld.value });
    }
    const ok = await store.runAction(
      () => connectConfigToProject(targetConfig, project.trim()),
      t("project.connected"),
      { project: project.trim(), config: targetConfig },
    );
    if (!ok) store.setPendingAnchor(null);
    if (ok) {
      projectOpen.value = false;
      projectTargetConfig.value = null;
      projectForm.value = { project: "" };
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
  await store.toggleConfig(data.item, !data.item.enabled);
}

function openConnectAgent(configName: string) {
  closeMenus();
  agentConnectConfig.value = configName;
  agentConnectTarget.value = "";
  agentConnectOpen.value = true;
  const candidates = agentConnectCandidates.value;
  if (candidates.length === 1) {
    agentConnectTarget.value = candidates[0].id;
  }
}

async function refreshLocalAgents(detectOnly = false) {
  if (!store.beginAction(t(detectOnly ? "agentConnect.refresh" : "actions.refreshing"))) return;
  refreshingAgents.value = true;
  try {
    if (detectOnly) {
      if (await store.refresh() === null) return;
      const candidates = agentConnectCandidates.value;
      if (!candidates.some((agent) => agent.id === agentConnectTarget.value)) {
        agentConnectTarget.value = candidates.length === 1 ? candidates[0].id : "";
      }
      toast.info(t("agentConnect.detected", { count: candidates.length }));
      return;
    }
    const previous = store.snapshot;
    const next = await refreshAgents();
    const known = new Set(previous?.packages.map((pkg) => pkg.id));
    const added = next.packages.filter((pkg) => !known.has(pkg.id)).length;
    const returnedRepl = known.has("pkg:node_repl") && !next.packages.some((pkg) => pkg.id === "pkg:node_repl");
    const arranged = store.applySnapshot(next);
    if (arranged || added || next.agents.length !== previous?.agents.length ||
        next.configs.length !== previous?.configs.length) fitCanvasView();
    if (!next.applyErrors?.length) {
      toast.success(t("toast.refreshed", {
        count: next.agents.filter((agent) => agent.scope === "global").length,
        added,
      }), { description: returnedRepl ? t("toast.replRestored") : undefined });
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    refreshingAgents.value = false;
    store.endAction();
  }
}

async function loadLogs() {
  logsLoading.value = true;
  try {
    logLines.value = await readLogs(500);
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    logsLoading.value = false;
  }
}

function openLogs() {
  logsOpen.value = true;
  void loadLogs();
}

async function loadSelfMcpStatus() {
  mcpLoading.value = true;
  try {
    mcpStatuses.value = await selfMcpStatus();
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    mcpLoading.value = false;
  }
}

function toggleMcpGuide(id: string) {
  expandedMcpGuide.value = expandedMcpGuide.value === id ? null : id;
}

async function copyMcpSnippet(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    toast.success(t("settings.mcpCopied"));
  } catch {
    toast.error(t("settings.mcpCopyFailed"));
  }
}

const selfMcpPaused = computed(() =>
  store.snapshot?.configs.some((config) => config.package === "icydog" && !config.enabled),
);

const allSelfMcpRegistered = computed(
  () =>
    mcpStatuses.value.length > 0 &&
    mcpStatuses.value.every((item) => item.state === "ok"),
);

const mcpGuides = computed<
  { id: string; name: string; hint: string; cli?: string; code: string }[]
>(() => {
  const cmd = mcpCommand.value;
  const quoted = JSON.stringify(cmd);
  const mcpServers = `{
  "mcpServers": {
    "icydog": {
      "command": ${quoted},
      "args": ["mcp"]
    }
  }
}`;
  const enabledServers = `{
  "mcpServers": {
    "icydog": {
      "type": "stdio",
      "command": ${quoted},
      "args": ["mcp"],
      "enabled": true
    }
  }
}`;
  const antigravity = `{
  "mcpServers": {
    "icydog": {
      "type": "stdio",
      "command": ${quoted},
      "args": ["mcp"],
      "disabled": false
    }
  }
}`;
  const opencode = `{
  "mcp": {
    "icydog": {
      "type": "local",
      "command": [${quoted}, "mcp"],
      "enabled": true
    }
  }
}`;
  const hermes = `mcp_servers:
  icydog:
    command: ${quoted}
    args:
      - mcp
    enabled: true`;
  const dsh = `- insert:
    - id: icydog-mcp-icydog
      name: "@deepseek-ai/dsh-mcp-client"
      config:
        serverName: icydog
        transport: stdio
        command: ${quoted}
        args:
          - mcp`;
  const zcode = `{
  "mcp": {
    "servers": {
      "icydog": {
        "type": "stdio",
        "command": ${quoted},
        "args": ["mcp"],
        "enabled": true
      }
    }
  }
}`;
  const codex = `[mcp_servers.icydog]
command = ${quoted}
args = ["mcp"]`;
  return [
    {
      id: "claude-code",
      name: "Claude Code",
      hint: t("settings.mcpGuides.claudeCode"),
      cli: `claude mcp add icydog -- ${shellArgument(cmd)} mcp`,
      code: mcpServers,
    },
    { id: "kimi-code", name: "Kimi Code", hint: t("settings.mcpGuides.kimiCode"), code: mcpServers },
    {
      id: "codex",
      name: "Codex CLI",
      hint: t("settings.mcpGuides.codex"),
      cli: `codex mcp add icydog -- ${shellArgument(cmd)} mcp`,
      code: codex,
    },
    {
      id: "gemini-cli",
      name: "Gemini CLI",
      hint: t("settings.mcpGuides.geminiCli"),
      cli: `gemini mcp add --scope user icydog ${shellArgument(cmd)} mcp`,
      code: mcpServers,
    },
    { id: "grok-build", name: "Grok Build", hint: t("settings.mcpGuides.grokBuild"), code: codex },
    { id: "opencode", name: "OpenCode", hint: t("settings.mcpGuides.opencode"), code: opencode },
    { id: "hermes", name: "Hermes Agent", hint: t("settings.mcpGuides.hermes"), code: hermes },
    { id: "pi", name: "Pi", hint: t("settings.mcpGuides.pi"), code: enabledServers },
    {
      id: "minimax-code",
      name: "MiniMax Code",
      hint: t("settings.mcpGuides.minimaxCode"),
      code: enabledServers,
    },
    {
      id: "deepseek-harness",
      name: "DeepSeek Harness",
      hint: t("settings.mcpGuides.deepseekHarness"),
      code: dsh,
    },
    {
      id: "antigravity",
      name: "Antigravity",
      hint: t("settings.mcpGuides.antigravity"),
      code: antigravity,
    },
    { id: "oh-my-pi", name: "Oh My Pi", hint: t("settings.mcpGuides.ohMyPi"), code: enabledServers },
    { id: "zcode", name: "ZCode", hint: t("settings.mcpGuides.zcode"), code: zcode },
    { id: "cursor", name: "Cursor", hint: t("settings.mcpGuides.cursor"), code: mcpServers },
  ];
});

async function submitRegisterSelfMcp() {
  if (mcpLoading.value || !store.beginAction()) return;
  mcpLoading.value = true;
  try {
    const statuses = await registerSelfMcp();
    mcpStatuses.value = statuses;
    // 注册会新增/更新 icydog 包与绑定，立即刷新画布而不是等 800ms 的 state 轮询。
    if (await store.refresh() === null) return;
    const failed = statuses.filter((item) => item.state !== "ok").length;
    if (statuses.length === 0) {
      toast.info(t("settings.mcpNoAgents"));
    } else if (failed > 0) {
      toast.error(t("settings.mcpRegisterConflict", { count: failed }));
    } else {
      toast.success(t("settings.mcpRegistered", { count: statuses.length }), {
        description: t("config.mcpReload"),
      });
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    mcpLoading.value = false;
    store.endAction();
  }
}

async function confirmUninstallCleanup() {
  if (preparingUninstall.value || restoring.value || mcpLoading.value || !nativeWindow) return;
  if (!store.beginAction()) return;
  preparingUninstall.value = true;
  uninstallError.value = "";
  try {
    // The backend exits the whole application, including the tray, on success.
    // Keep the dialog locked until then so no further actions can write state.
    await prepareUninstall();
  } catch (err) {
    uninstallError.value = localizeError(err);
    preparingUninstall.value = false;
    await store.refresh();
    await loadSelfMcpStatus();
    store.endAction();
  }
}

async function confirmRestoreAll() {
  if (restoring.value || !store.beginAction()) return;
  restoring.value = true;
  try {
    const report = await restoreAll();
    store.applySnapshot(report.snapshot);
    await loadSelfMcpStatus();
    restoreConfirmOpen.value = false;
    if (report.errors.length > 0) {
      toast.error(t("settings.restorePartial", { count: report.errors.length }));
      for (const err of report.errors.slice(0, 3)) toast.error(localizeError(err));
    } else if (report.changed.length === 0) {
      toast.info(t("settings.restoreNothing"));
    } else {
      toast.success(t("settings.restoreDone", { count: report.changed.length }));
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    restoring.value = false;
    store.endAction();
  }
}

function mcpStateLabel(item: SelfMcpStatus) {
  switch (item.state) {
    case "ok":
      return t("settings.mcpStateOk");
    case "missing":
      return t(selfMcpPaused.value ? "status.disabled" : "settings.mcpStateMissing");
    case "conflict":
      return t("settings.mcpStateConflict");
    default:
      return t("settings.mcpStateError");
  }
}

watch(settingsOpen, (open) => {
  if (open) void loadSelfMcpStatus();
  else expandedMcpGuide.value = null;
});

async function submitConnectAgent() {
  const configName = agentConnectConfig.value;
  const targetId = agentConnectTarget.value;
  if (!configName) return;
  if (!targetId) {
    toast.error(t("agentConnect.required"));
    return;
  }
  connectingAgent.value = true;
  try {
    const ok = await store.runAction(
      () => bindAgentConfig(targetId.replace("agent:", ""), configName),
      t("agentConnect.connected"),
      { agentId: targetId },
    );
    if (ok) {
      agentConnectOpen.value = false;
      agentConnectConfig.value = null;
      agentConnectTarget.value = "";
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    connectingAgent.value = false;
  }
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
  if (!store.beginAction(t("actions.applying"))) return;
  applying.value = true;
  try {
    const report = await applyAll();
    const refreshed = await store.refresh();
    const writeErrorsReported = refreshed !== null && store.snapshot?.applyErrors?.length;
    if (report.errors.length > 0) {
      if (!writeErrorsReported) toast.error(t("toast.applyErrors", { count: report.errors.length }));
      for (const err of report.errors.slice(0, 3)) toast.error(localizeError(err));
      return;
    }
    if (refreshed === null || writeErrorsReported) return;
    const pending = store.snapshot?.agents.filter(
      (agent) => agent.scope === "project" && agent.status === "pending",
    ).length;
    const unresolved = store.snapshot?.agents.filter(
      (agent) => agent.status !== "ok" && agent.status !== "pending",
    ).length;
    if (unresolved) {
      toast.warning(t("toast.unresolved", { count: unresolved }));
    } else if (pending) {
      toast.warning(t("project.applyPending", { count: pending }), {
        description: t("project.activationHint"),
      });
    } else if (report.changed.length > 0) {
      toast.success(t("toast.applied", { count: report.changed.length }));
    } else {
      toast.info(t("toast.upToDate"));
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    applying.value = false;
    store.endAction();
  }
}

const doctorOpen = ref(false);
const diagnosis = ref<DoctorReport | null>(null);

async function checkDoctor(fix = false) {
  if (!store.beginAction(t(fix ? "actions.applying" : "actions.diagnosing"))) return;
  try {
    const report = await runDoctor(fix);
    diagnosis.value = report;
    if (fix && await store.refresh() === null) return;
    doctorOpen.value = report.errors.length > 0 || report.diagnostics.length > 0;
    if (!doctorOpen.value) {
      toast.success(report.changed.length
        ? t("toast.doctorFixed", { count: report.changed.length })
        : t("toast.doctorClean"));
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    store.endAction();
  }
}
</script>

<template>
  <div class="flex h-screen flex-col bg-background text-foreground">
    <header
      class="app-titlebar flex h-11 shrink-0 select-none items-center justify-between gap-3 border-b border-border pl-4"
      :class="{ 'native-mac-titlebar': isMac && nativeWindow }"
      data-tauri-drag-region
    >
      <div class="pointer-events-none flex min-w-0 items-center gap-2.5">
        <!-- Native macOS owns its traffic lights. Draw them only in previews. -->
        <div v-if="isMac && !nativeWindow" class="window-controls mac-controls pointer-events-auto">
          <button
            type="button"
            :aria-label="t('tooltip.close')"
            :title="t('tooltip.closeToMenuBar')"
            @click.stop="closeWindow"
          >
            <X />
          </button>
          <button
            type="button"
            :aria-label="t('tooltip.minimize')"
            :title="t('tooltip.minimize')"
            @click.stop="minimizeWindow"
          >
            <Minus />
          </button>
          <button
            type="button"
            :aria-label="t('tooltip.fullscreen')"
            :title="t('tooltip.fullscreen')"
            @click.stop="toggleMaximizeWindow"
          >
            <svg viewBox="0 0 10 10" fill="currentColor" aria-hidden="true">
              <path d="M1 1h6L1 7zM9 9H3l6-6z" />
            </svg>
          </button>
        </div>
        <span class="flex shrink-0 items-center gap-1.5 text-sm font-semibold tracking-tight">
          <img :src="logoUrl" alt="" class="size-5 shrink-0 rounded-[4px] object-cover" />
          icydog
        </span>
        <div class="pointer-events-auto flex min-w-0 items-center gap-1">
          <span v-if="store.operation || store.loading" role="status" aria-live="polite"
            class="truncate text-xs text-muted-foreground">
            {{ store.operation || t("actions.loading") }}
          </span>
          <HintTooltip v-else :content="stateDirLabel" side="bottom">
            <span
              class="pointer-events-auto hidden translate-y-[3px] truncate font-mono text-[11px] text-muted-foreground xl:inline"
            >
              {{ stateDirLabel }}
            </span>
          </HintTooltip>
          <HintTooltip :content="openFolderLabel()" side="bottom">
            <button
              type="button"
              :aria-label="openFolderLabel()"
              :disabled="!store.stateDir"
              class="pointer-events-auto flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
              @click.stop="revealStateDir"
            >
              <FolderOpen class="size-3.5" />
            </button>
          </HintTooltip>
        </div>
      </div>
      <div class="flex h-full shrink-0 items-center gap-3">
        <div class="app-actions flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="sm"
            :disabled="store.busy || store.loading"
            :title="t('actions.refreshHint')"
            @click="refreshLocalAgents()"
          >
            <RefreshCw
              class="size-3.5"
              :class="(store.loading || refreshingAgents) && 'animate-spin'"
            />
            {{ t("actions.refresh") }}
          </Button>
          <Button variant="ghost" size="sm" :disabled="store.busy || store.loading" @click="checkDoctor()">
            <Stethoscope class="size-3.5" /> {{ t("actions.doctor") }}
          </Button>
          <Button variant="ghost" size="sm" @click.stop="openLogs">
            <ScrollText class="size-3.5" /> {{ t("actions.logs") }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            :title="t('actions.settings') + '  ' + shortcut(',')"
            @click.stop="settingsOpen = true"
          >
            <SettingsIcon class="size-3.5" /> {{ t("actions.settings") }}
          </Button>
          <Button size="sm" :disabled="store.busy || store.loading" @click="applyEverything">
            <Play class="size-3.5" /> {{ t(applying ? "actions.applying" : "actions.apply") }}
          </Button>
        </div>
        <div v-if="!isMac" class="window-controls windows-controls flex h-full items-center">
          <HintTooltip :content="t('tooltip.minimize')" side="bottom">
            <button
              type="button"
              :aria-label="t('tooltip.minimize')"
              class="hover:bg-accent"
              @click.stop="minimizeWindow"
            >
              <svg viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5h10" /></svg>
            </button>
          </HintTooltip>
          <HintTooltip :content="t(isMaximized ? 'tooltip.restore' : 'tooltip.maximize')" side="bottom">
            <button
              type="button"
              :aria-label="t(isMaximized ? 'tooltip.restore' : 'tooltip.maximize')"
              class="hover:bg-accent"
              @click.stop="toggleMaximizeWindow"
            >
              <svg viewBox="0 0 10 10" aria-hidden="true">
                <path v-if="isMaximized" d="M.5 2.5h7v7h-7z M2.5 2.5v-2h7v7h-2" />
                <rect v-else x=".5" y=".5" width="9" height="9" rx=".75" />
              </svg>
            </button>
          </HintTooltip>
          <HintTooltip :content="t('tooltip.closeToTray')" side="bottom">
            <button
              type="button"
              :aria-label="t('tooltip.close')"
              class="hover:bg-[#c42b1c] hover:text-white"
              @click.stop="closeWindow"
            >
              <svg viewBox="0 0 10 10" aria-hidden="true"><path d="m.5.5 9 9m0-9-9 9" /></svg>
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
        :multi-selection-key-code="isMac ? 'Meta' : 'Control'"
        :zoom-activation-key-code="isMac ? 'Meta' : 'Control'"
        :zoom-on-double-click="false"
        :connect-on-click="false"
        :connection-drag-threshold="0"
        :pro-options="{ hideAttribution: true }"
        :min-zoom="0.25"
        :max-zoom="2"
        :fit-view="true"
        :fit-view-options="fitOptions"
        @viewport-change="store.setViewport"
        @connect-start="startConnecting"
        @connect-end="onConnectEnd"
        @node-click="onNodeClick"
        @node-context-menu="onNodeContextMenu"
        @node-mouse-enter="(e) => hoverNode(e.node.id)"
        @node-mouse-leave="hoverNode(null)"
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
          <HintTooltip :content="t('actions.help') + '  ' + shortcut('/')" side="right">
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
            <HintTooltip :content="t('tooltip.zoomIn') + '  ' + shortcut('+')" side="right">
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
            <HintTooltip :content="t('tooltip.zoomOut') + '  ' + shortcut('−')" side="right">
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
            <HintTooltip :content="t('tooltip.arrange')" side="right">
              <button
                type="button"
                class="vue-flow__controls-button"
                :aria-label="t('tooltip.arrange')"
                :disabled="store.busy || store.loading || !nodes.length"
                @click="store.arrange(); fitCanvasView()"
              >
                <LayoutGrid />
              </button>
            </HintTooltip>
            <HintTooltip :content="t('tooltip.fitView') + '  ' + shortcut('0')" side="right">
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
        <MiniMap
          :width="minimapWidth"
          :height="Math.round(minimapWidth * 0.75)"
          pannable
          zoomable
          aria-label=""
        />
      </VueFlow>

      <div
        v-if="store.snapshot && store.snapshot.packages.length === 0"
        class="pointer-events-none absolute inset-0 flex items-center justify-center bg-muted/40"
      >
        <div class="text-base font-medium text-foreground/85">
          {{ t(isMac ? "canvas.emptyHintMac" : "canvas.emptyHint") }}
        </div>
      </div>
    </main>

    <!-- Canvas context menu -->
    <div
      v-if="canvasMenu"
      class="fixed z-50 w-[208px] rounded-md border border-border bg-popover p-1 text-popover-foreground shadow-md"
      :style="menuStyle(canvasMenu, 208, 52)"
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
        <kbd class="ml-auto font-sans text-xs text-muted-foreground">{{ shortcut("O") }}</kbd>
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
          v-if="actionNodeData.item.kind === 'skill'"
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openCreateConfig(actionNodeData.item.name)"
        >
          <Plus class="size-3.5" /> {{ t("menu.newConfig") }}
        </button>
        <div class="my-1 h-px bg-border" />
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

        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openConnectProject(actionNodeData.item.name)"
        >
          <FolderPlus class="size-3.5" /> {{ t("menu.connectProject") }}
        </button>
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openConnectAgent(actionNodeData.item.name)"
        >
          <BotMessageSquare class="size-3.5" /> {{ t("menu.connectAgent") }}
        </button>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full items-center gap-2 rounded-sm px-2 py-1.5 text-left text-sm hover:bg-accent"
          @click="openNodePanel"
        >
          <Eye class="size-3.5" /> {{ t("menu.openConfigPanel") }}
        </button>
      </template>
    </div>

    <InspectorSheet />

    <Dialog v-model:open="doctorOpen">
      <DialogContent v-if="diagnosis" class="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{{ t("doctor.results") }}</DialogTitle>
          <DialogDescription>{{ t("doctor.hint") }}</DialogDescription>
        </DialogHeader>
        <div class="max-h-[45vh] space-y-2 overflow-y-auto break-words text-sm" aria-live="polite">
          <p v-if="diagnosis.changed.length" class="text-muted-foreground">
            {{ t("toast.applied", { count: diagnosis.changed.length }) }}
          </p>
          <p v-for="(error, i) in diagnosis.errors" :key="'error-' + i" class="text-destructive">
            {{ localizeError(error) }}
          </p>
          <p v-for="(diag, i) in diagnosis.diagnostics" :key="i"
            :class="diag.level === 'error' && 'text-destructive'">
            {{ localizeError(diag.message) }}
          </p>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="doctorOpen = false">{{ t("tooltip.close") }}</Button>
          <Button size="sm" :disabled="store.busy || store.loading" @click="checkDoctor(true)">
            {{ t(store.busy ? "actions.applying" : "doctor.reapply") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog :open="importOpen" @update:open="(open) => { if (!creatingImport) importOpen = open }">
      <DialogContent class="sm:max-w-md" :show-close-button="!creatingImport">
        <DialogHeader>
          <DialogTitle>{{ t("import.title") }}</DialogTitle>
          <DialogDescription>{{ t("import.description") }}</DialogDescription>
        </DialogHeader>
        <form id="import-package" class="space-y-3" @submit.prevent="submitImport">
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
                :disabled="creatingImport"
                class="flex-1"
                :placeholder="t('import.sourcePlaceholder')"
              />
              <Button type="button" variant="outline" size="sm" :disabled="creatingImport" @click="pickLocalFolder">
                <FolderOpen class="size-3.5" /> {{ t("import.pickFolder") }}
              </Button>
            </div>
          </div>
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("import.name") }}</label>
            <Input v-model="importForm.name" :disabled="creatingImport" :placeholder="t('import.namePlaceholder')" />
          </div>
        </form>
        <DialogFooter>
          <Button variant="outline" size="sm" :disabled="creatingImport" @click="importOpen = false">{{ t("import.cancel") }}</Button>
          <Button type="submit" form="import-package" size="sm"
            :disabled="store.busy || store.loading || !importForm.source.trim()">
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
          <DialogTitle>
            {{ projectTargetConfig ? t("project.connectTitle") : t("project.title") }}
          </DialogTitle>
          <DialogDescription>
            {{
              projectTargetConfig
                ? t("project.connectDescription", { config: projectTargetConfig })
                : t("project.description")
            }}
          </DialogDescription>
        </DialogHeader>
        <div class="space-y-3">
          <div class="space-y-1.5">
            <label class="text-xs font-medium">{{ t("project.path") }}</label>
            <div class="flex gap-2">
              <Input
                v-model="projectForm.project"
                class="flex-1"
                :placeholder="isMac ? '/Users/you/work/my-project' : 'D:\\work\\my-project'"
              />
              <Button type="button" variant="outline" size="sm" @click="pickProjectFolder">
                <FolderOpen class="size-3.5" /> {{ t("project.pickFolder") }}
              </Button>
            </div>
          </div>
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="projectOpen = false">{{ t("project.cancel") }}</Button>
          <Button size="sm" :disabled="addingProject" @click="submitAddProject">
            {{
              addingProject
                ? t(projectTargetConfig ? "project.connecting" : "project.adding")
                : t(projectTargetConfig ? "project.connect" : "project.add")
            }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog v-model:open="agentConnectOpen">
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle class="flex items-center gap-1">
            {{ t("agentConnect.title") }}
            <HintTooltip :content="t('agentConnect.refresh')">
              <button
                type="button"
                :aria-label="t('agentConnect.refresh')"
                :disabled="store.busy || store.loading"
                class="flex size-6 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:opacity-50"
                @click="refreshLocalAgents(true)"
              >
                <RefreshCw class="size-3.5" :class="refreshingAgents && 'animate-spin'" />
              </button>
            </HintTooltip>
          </DialogTitle>
          <DialogDescription>
            {{ t("agentConnect.description", { config: agentConnectConfig ?? "" }) }}
          </DialogDescription>
        </DialogHeader>
        <div v-if="agentConnectCandidates.length > 0" class="space-y-1.5">
          <button
            v-for="agent in agentConnectCandidates"
            :key="agent.id"
            type="button"
            class="flex w-full items-center justify-between gap-3 rounded-md border px-3 py-2 text-left transition-colors"
            :class="
              agentConnectTarget === agent.id
                ? 'border-primary bg-accent'
                : 'border-border hover:bg-accent/60'
            "
            @click="agentConnectTarget = agent.id"
          >
            <span class="flex min-w-0 items-center gap-2">
              <AgentLogo
                :client="agent.client"
                :scope="agent.scope"
                class="size-3.5 shrink-0"
              />
              <span class="min-w-0">
                <span class="block truncate text-sm font-medium">{{ agentDisplayLabel(agent) }}</span>
                <span class="block truncate text-[11px] text-muted-foreground">
                  {{ t("agentConnect.globalHint") }}
                </span>
              </span>
            </span>
            <span
              class="flex size-4 shrink-0 items-center justify-center rounded-full border"
              :class="agentConnectTarget === agent.id ? 'border-primary' : 'border-border'"
            >
              <span
                v-if="agentConnectTarget === agent.id"
                class="size-2 rounded-full bg-primary"
              />
            </span>
          </button>
        </div>
        <div
          v-else
          class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
        >
          {{ t("menu.noBindableAgents") }}
        </div>
        <DialogFooter>
          <Button variant="outline" size="sm" @click="agentConnectOpen = false">
            {{ t("agentConnect.cancel") }}
          </Button>
          <Button
            size="sm"
            :disabled="connectingAgent || !agentConnectTarget"
            @click="submitConnectAgent"
          >
            {{ connectingAgent ? t("agentConnect.connecting") : t("agentConnect.connect") }}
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
        <div class="min-h-0 flex-1 space-y-6 overflow-y-auto p-5">
          <section class="space-y-2.5">
            <h3 class="text-xs font-semibold tracking-wide text-foreground">
              {{ t("settings.general") }}
            </h3>
            <div class="divide-y divide-border rounded-md border border-border bg-muted/20 px-3">
              <div class="flex items-center justify-between gap-3 py-2.5">
                <span class="text-sm font-medium">{{ t("settings.language") }}</span>
                <Select :model-value="locale" @update:model-value="(value: any) => setLocale(value as Locale)">
                  <SelectTrigger size="sm" class="w-[140px]">
                    <SelectValue>{{ languageLabel }}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="zh">中文</SelectItem>
                    <SelectItem value="en">English</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div class="flex items-center justify-between gap-3 py-2.5">
                <span class="text-sm font-medium">{{ t("settings.theme") }}</span>
                <Select :model-value="theme" @update:model-value="(value: any) => setTheme(value as Theme)">
                  <SelectTrigger size="sm" class="w-[140px]">
                    <SelectValue>{{ themeLabel }}</SelectValue>
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="system">{{ t("settings.themeSystem") }}</SelectItem>
                    <SelectItem value="dark">{{ t("settings.themeDark") }}</SelectItem>
                    <SelectItem value="light">{{ t("settings.themeLight") }}</SelectItem>
                  </SelectContent>
                </Select>
              </div>
              <div class="space-y-1 py-2.5">
                <div class="flex items-center justify-between gap-2">
                  <div class="flex flex-wrap items-baseline gap-x-2">
                    <span class="text-sm font-medium">{{ t("settings.configCenter") }}</span>
                    <span v-if="stateDirDetails" class="text-[11px] text-muted-foreground">
                      {{ stateDirDetails }}
                    </span>
                  </div>
                  <Button
                    variant="outline"
                    size="sm"
                    class="h-7 shrink-0 px-2 text-xs"
                    :disabled="!store.stateDir"
                    :title="openFolderLabel()"
                    @click="revealStateDir"
                  >
                    <FolderOpen class="size-3.5" />
                    {{ t("actions.openFolder") }}
                  </Button>
                </div>
                <div class="select-text break-all font-mono text-xs leading-relaxed">{{ stateDirLabel }}</div>
              </div>
            </div>
          </section>

          <section class="space-y-3">
            <div class="space-y-1">
              <h3 class="text-xs font-semibold tracking-wide text-foreground">
                {{ t("settings.mcp") }}
              </h3>
              <p class="text-xs leading-relaxed text-muted-foreground">
                {{ t("settings.mcpDescription") }}
              </p>
            </div>
            <div class="flex items-center justify-between gap-2">
              <span class="text-xs font-medium text-foreground">{{ t("settings.mcpStatus") }}</span>
              <Button
                variant="outline"
                size="sm"
                class="h-7 px-2.5 text-xs"
                :disabled="mcpLoading || store.busy || store.loading"
                @click="submitRegisterSelfMcp"
              >
                <RefreshCw v-if="mcpLoading" class="size-3 animate-spin" />
                {{ t(selfMcpPaused ? "settings.mcpResume" :
                  allSelfMcpRegistered ? "settings.mcpReRegister" : "settings.mcpRegister") }}
              </Button>
            </div>
            <ul
              v-if="mcpStatuses.length > 0"
              class="divide-y divide-border overflow-hidden rounded-md border border-border bg-muted/20"
            >
              <li
                v-for="item in mcpStatuses"
                :key="item.client"
                class="px-3 py-2 text-xs"
              >
                <div class="flex items-center justify-between gap-2">
                  <span class="flex min-w-0 items-center gap-1.5">
                    <AgentLogo :client="item.client" class="size-3.5 shrink-0" />
                    <span class="truncate font-medium">{{ item.clientLabel }}</span>
                  </span>
                  <span
                    class="flex shrink-0 items-center gap-1.5 text-[11px]"
                    :class="
                      item.state === 'ok'
                        ? 'text-foreground'
                        : item.state === 'missing'
                          ? 'text-amber-600 dark:text-amber-400'
                          : 'text-destructive'
                    "
                  >
                    <span
                      class="size-1.5 rounded-full"
                      :class="
                        item.state === 'ok'
                          ? 'bg-green-500'
                          : item.state === 'missing'
                            ? 'bg-amber-500'
                            : 'bg-destructive'
                      "
                    />
                    {{ mcpStateLabel(item) }}
                  </span>
                </div>
                <div class="mt-0.5 truncate font-mono text-[10px] text-muted-foreground" :title="item.path">
                  {{ item.path }}
                </div>
                <div v-if="item.message" class="mt-0.5 break-all text-[10px] text-muted-foreground">
                  {{ localizeError(item.message) }}
                </div>
              </li>
            </ul>
            <p
              v-else-if="mcpLoading"
              class="rounded-md border border-dashed border-border px-3 py-2.5 text-xs text-muted-foreground"
            >
              {{ t("settings.mcpLoading") }}
            </p>
            <p
              v-else
              class="rounded-md border border-dashed border-border px-3 py-2.5 text-xs text-muted-foreground"
            >
              {{ t("settings.mcpNoAgents") }}
            </p>
            <details class="group overflow-hidden rounded-md border border-border">
              <summary
                class="flex cursor-pointer list-none items-center justify-between bg-muted/20 px-3 py-2 text-xs font-medium text-foreground transition-colors select-none hover:bg-accent focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&::-webkit-details-marker]:hidden"
              >
                <span>{{ t("settings.mcpManual", { count: mcpGuides.length }) }}</span>
                <ChevronDown
                  class="size-3.5 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
                />
              </summary>
              <div class="divide-y divide-border border-t border-border">
                <div v-for="guide in mcpGuides" :key="guide.id">
                  <button
                    type="button"
                    class="flex w-full cursor-pointer items-center justify-between gap-2 px-3 py-2 text-left text-xs font-medium transition-colors hover:bg-accent"
                    :aria-expanded="expandedMcpGuide === guide.id"
                    @click="toggleMcpGuide(guide.id)"
                  >
                    <span class="flex min-w-0 items-center gap-2">
                      <AgentLogo :client="guide.id" class="size-4 shrink-0" />
                      <span>{{ guide.name }}</span>
                    </span>
                    <ChevronDown
                      class="size-3.5 shrink-0 text-muted-foreground transition-transform"
                      :class="expandedMcpGuide === guide.id && 'rotate-180'"
                    />
                  </button>
                  <div
                    v-if="expandedMcpGuide === guide.id"
                    class="space-y-2 border-t border-border bg-muted/20 px-3 py-2.5"
                  >
                    <p class="text-[11px] leading-relaxed text-muted-foreground">{{ guide.hint }}</p>
                    <div v-if="guide.cli" class="space-y-1">
                      <div class="flex items-center justify-between gap-2">
                        <span class="text-[10px] font-medium text-muted-foreground">
                          {{ t("settings.mcpCli") }} · {{ isMac ? "zsh" : "PowerShell" }}
                        </span>
                        <button
                          type="button"
                          class="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                          @click="copyMcpSnippet(guide.cli!)"
                        >
                          <Copy class="size-3" />
                          {{ t("settings.mcpCopy") }}
                        </button>
                      </div>
                      <pre
                        class="overflow-x-auto rounded-md border border-border bg-muted/40 px-2.5 py-2 font-mono text-[10px] leading-relaxed"
                      >{{ guide.cli }}</pre>
                    </div>
                    <div class="space-y-1">
                      <div class="flex items-center justify-between gap-2">
                        <span class="text-[10px] font-medium text-muted-foreground">
                          {{ t("settings.mcpConfig") }}
                        </span>
                        <button
                          type="button"
                          class="inline-flex cursor-pointer items-center gap-1 rounded px-1.5 py-0.5 text-[10px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                          @click="copyMcpSnippet(guide.code)"
                        >
                          <Copy class="size-3" />
                          {{ t("settings.mcpCopy") }}
                        </button>
                      </div>
                      <pre
                        class="overflow-x-auto rounded-md border border-border bg-muted/40 px-2.5 py-2 font-mono text-[10px] leading-relaxed"
                      >{{ guide.code }}</pre>
                    </div>
                  </div>
                </div>
              </div>
              <p class="border-t border-border bg-muted/20 px-3 py-2 text-[11px] leading-relaxed text-muted-foreground [overflow-wrap:anywhere]">
                {{ t("settings.mcpNote", { dir: stateDirLabel }) }}
              </p>
            </details>
            <p class="text-[11px] leading-relaxed text-muted-foreground">
              {{ t("settings.mcpManualHint") }}
            </p>
          </section>

          <section class="space-y-2.5 border-t border-border pt-5">
            <h3 class="text-xs font-semibold tracking-wide text-foreground">
              {{ t("settings.restore") }}
            </h3>
            <p class="text-xs leading-relaxed text-muted-foreground">
              {{ t("settings.restoreDescription") }}
            </p>
            <p
              class="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs leading-relaxed text-amber-700 dark:text-amber-300"
            >
              {{ t("settings.restoreKeepHint") }}
            </p>
            <Button
              type="button"
              variant="destructive"
              size="sm"
              class="w-full"
              :disabled="restoring"
              @click="restoreConfirmOpen = true"
            >
              <RotateCcw class="size-3.5" />
              {{ restoring ? t("settings.restoring") : t("settings.restoreButton") }}
            </Button>
          </section>

          <section class="space-y-2.5 border-t border-border pt-5">
            <h3 class="text-xs font-semibold tracking-wide text-foreground">
              {{ t("settings.uninstall") }}
            </h3>
            <p class="text-xs leading-relaxed text-muted-foreground">{{ uninstallSteps }}</p>
            <p class="text-xs leading-relaxed text-muted-foreground">
              {{ t("settings.uninstallDescription") }}
            </p>
            <p class="text-xs font-medium leading-relaxed">{{ t("settings.uninstallWarning") }}</p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              class="w-full"
              :disabled="mcpLoading || restoring || preparingUninstall"
              @click="uninstallError = ''; uninstallConfirmOpen = true"
            >
              <Power class="size-3.5" />
              {{ t("settings.uninstallButton") }}
            </Button>
          </section>
        </div>
      </SheetContent>
    </Sheet>

    <!-- Keep this dialog after Settings so its portal sits above the sheet overlay. -->
    <Dialog
      :open="restoreConfirmOpen"
      @update:open="(navOpen: boolean) => { if (!navOpen && !restoring) restoreConfirmOpen = false }"
    >
      <DialogContent class="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{{ t("settings.restoreConfirmTitle") }}</DialogTitle>
          <DialogDescription>{{ t("settings.restoreConfirmDescription") }}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            size="sm"
            :disabled="restoring"
            @click="restoreConfirmOpen = false"
          >
            {{ t("inspector.cancel") }}
          </Button>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            :disabled="restoring"
            @click="confirmRestoreAll"
          >
            {{ restoring ? t("settings.restoring") : t("settings.restoreButton") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Dialog
      :open="uninstallConfirmOpen"
      @update:open="(open: boolean) => { if (!open && !preparingUninstall) uninstallConfirmOpen = false }"
    >
      <DialogContent :show-close-button="!preparingUninstall" class="max-h-[90vh] overflow-y-auto sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{{ t("settings.uninstallConfirmTitle") }}</DialogTitle>
          <DialogDescription>{{ t("settings.uninstallDescription") }}</DialogDescription>
        </DialogHeader>
        <div class="space-y-3 text-sm leading-relaxed">
          <p class="rounded-md border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-amber-800 dark:text-amber-300">
            {{ t("settings.uninstallWarning") }}
          </p>
          <p>{{ uninstallSteps }}</p>
          <p class="text-xs text-muted-foreground">
            {{ t("settings.uninstallReopen") }}
          </p>
          <p v-if="!nativeWindow" class="text-xs text-muted-foreground">{{ t("settings.uninstallPreview") }}</p>
          <div v-if="uninstallError" role="alert" class="space-y-1 text-destructive">
            <p>{{ t("settings.uninstallFailed") }}</p>
            <p class="max-h-24 select-text overflow-y-auto break-all text-xs">{{ uninstallError }}</p>
          </div>
        </div>
        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            size="sm"
            :disabled="preparingUninstall"
            @click="uninstallConfirmOpen = false"
          >
            {{ t("inspector.cancel") }}
          </Button>
          <Button
            type="button"
            variant="destructive"
            size="sm"
            :disabled="!nativeWindow || preparingUninstall || mcpLoading || restoring"
            @click="confirmUninstallCleanup"
          >
            {{ t(preparingUninstall ? "settings.uninstallBusy" : "settings.uninstallConfirm") }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>

    <Sheet v-model:open="logsOpen">
      <SheetContent side="right" class="w-[560px] gap-0 p-0 sm:max-w-[560px]">
        <SheetHeader class="border-b border-border p-5">
          <div class="flex items-center gap-2">
            <ScrollText class="size-4" />
            <SheetTitle class="text-base">{{ t("logs.title") }}</SheetTitle>
            <Button
              variant="ghost"
              size="sm"
              class="h-7 px-2 text-xs"
              :disabled="logsLoading"
              @click="loadLogs"
            >
              <RefreshCw class="size-3" :class="logsLoading && 'animate-spin'" />
              {{ t("logs.refresh") }}
            </Button>
          </div>
          <SheetDescription>{{ t("logs.description") }}</SheetDescription>
        </SheetHeader>
        <div class="min-h-0 flex-1 overflow-y-auto p-4">
          <p v-if="!logsLoading && logLines.length === 0" class="text-xs text-muted-foreground">
            {{ t("logs.empty") }}
          </p>
          <div
            v-else
            class="font-mono text-[11px] leading-relaxed break-all text-muted-foreground"
          >
            <div v-for="(entry, index) in logEntries" :key="index" class="whitespace-pre-wrap">
              <span v-if="entry.time" class="text-teal-600 dark:text-teal-400">{{ entry.time }}</span
              >{{ entry.rest }}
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
        <div class="flex-1 space-y-6 overflow-y-auto p-5">
          <section v-for="section in helpSections" :key="section.id" class="space-y-2.5">
            <h2
              v-if="section.group"
              class="border-b border-border pb-1.5 text-sm font-semibold text-foreground"
            >
              {{ section.group }}
            </h2>
            <h3 class="text-xs font-semibold tracking-wide text-foreground">{{ section.title }}</h3>
            <template v-for="(block, index) in section.blocks" :key="index">
              <p
                v-if="block.kind === 'p'"
                class="text-[13px] leading-relaxed text-muted-foreground"
              >
                {{ block.text }}
              </p>
              <div
                v-else-if="block.kind === 'prompt'"
                class="rounded-md border border-primary/40 bg-primary/5 px-3 py-2 text-[13px] leading-relaxed text-foreground"
              >
                {{ block.text }}
              </div>
              <div v-else-if="block.kind === 'code'" class="space-y-1">
                <div v-if="block.label" class="text-[11px] text-muted-foreground">
                  {{ block.label }}
                </div>
                <pre
                  class="overflow-x-auto whitespace-pre-wrap break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-[11px] leading-relaxed text-foreground"
                >{{ block.text }}</pre>
              </div>
              <ul v-else-if="block.kind === 'list'" class="space-y-2.5">
                <li v-for="(item, itemIndex) in block.items" :key="itemIndex" class="space-y-1">
                  <div class="flex gap-2 text-[13px] leading-relaxed text-muted-foreground">
                    <span class="mt-1.5 size-1 shrink-0 rounded-full bg-muted-foreground/60" />
                    <span>{{ item.text }}</span>
                  </div>
                  <pre
                    v-if="item.code"
                    class="ml-3 whitespace-pre-wrap break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-[11px] leading-relaxed text-foreground"
                  >{{ item.code }}</pre>
                </li>
              </ul>
              <details
                v-else-if="block.kind === 'kv'"
                class="group rounded-md border border-border bg-muted/40"
              >
                <summary
                  class="flex cursor-pointer list-none items-center justify-between px-3 py-2 text-xs font-medium text-foreground select-none [&::-webkit-details-marker]:hidden"
                >
                  <span>{{ block.label }}</span>
                  <ChevronDown
                    class="size-3.5 shrink-0 text-muted-foreground transition-transform group-open:rotate-180"
                  />
                </summary>
                <div class="divide-y divide-border border-t border-border">
                  <div
                    v-for="item in block.items"
                    :key="item.name"
                    class="flex flex-col gap-0.5 px-3 py-1.5"
                  >
                    <span class="font-mono text-[11px] leading-relaxed break-all text-foreground">
                      {{ item.name }}
                    </span>
                    <span class="text-[12px] leading-relaxed text-muted-foreground">
                      {{ item.desc }}
                    </span>
                  </div>
                </div>
              </details>
              <div v-else-if="block.kind === 'store'" class="space-y-1">
                <div class="text-[11px] text-muted-foreground">{{ t("help.storageOpen") }}</div>
                <button
                  type="button"
                  class="flex w-full items-start gap-2 rounded-md border border-border bg-muted/40 px-3 py-2 text-left font-mono text-[11px] break-all text-foreground transition-colors hover:bg-accent"
                  :title="openFolderLabel()"
                  @click="openStoreFolder"
                  :disabled="!store.stateDir"
                >
                  <FolderOpen class="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                  <span class="min-w-0 break-all">{{ storePath }}</span>
                </button>
              </div>
            </template>
          </section>
        </div>
      </SheetContent>
    </Sheet>

    <Toaster position="top-right" :offset="{ top: 56, right: 16 }" />
  </div>
</template>

<style>
.app-titlebar {
  font-family: "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI", system-ui, sans-serif;
}
html[data-platform="macos"] .app-titlebar {
  padding-right: 14px;
  font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", system-ui, sans-serif;
}
.app-titlebar.native-mac-titlebar {
  /* The native overlay's last control ends at x=70. */
  padding-left: 86px;
}
.windows-controls button {
  display: grid;
  place-items: center;
  width: 46px;
  height: 100%;
  cursor: default;
  transition: background-color 100ms, color 100ms;
}
.windows-controls svg {
  width: 10px;
  height: 10px;
  stroke: currentColor;
  fill: none;
}
.mac-controls {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-right: 5px;
  flex-shrink: 0;
}
.mac-controls button {
  display: grid;
  place-items: center;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  color: rgb(0 0 0 / 60%);
  box-shadow: inset 0 0 0 0.5px rgb(0 0 0 / 17%);
  cursor: default;
}
.mac-controls button:nth-child(1) { background-color: #ff5f57; }
.mac-controls button:nth-child(2) { background-color: #febc2e; }
.mac-controls button:nth-child(3) { background-color: #28c840; }
.mac-controls svg {
  width: 10px;
  height: 10px;
  stroke-width: 3;
  opacity: 0;
}
.mac-controls:is(:hover, :focus-within) svg {
  opacity: 1;
}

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
  cursor: pointer;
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
  cursor: pointer;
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
  cursor: pointer !important;
}
.is-pan-pressed .vue-flow__pane,
.is-pan-pressed .vue-flow__pane::before {
  cursor: pointer !important;
}
.vue-flow__pane,
.vue-flow__pane::before,
.vue-flow__pane.draggable::before {
  cursor: pointer;
}
.vue-flow__pane.dragging::before {
  cursor: pointer;
}
.vue-flow__node,
.vue-flow__node.selectable,
.vue-flow__node.draggable,
.vue-flow__node.draggable.dragging {
  cursor: default;
}
.vue-flow__nodesselection-rect {
  cursor: default;
}
.vue-flow__node .vue-flow__handle:not(.icydog-tail-handle) {
  cursor: default;
}
.vue-flow__minimap,
.vue-flow__minimap * {
  cursor: pointer;
}
.vue-flow__edge.cursor-pointer {
  cursor: pointer;
}
.vue-flow__edge.icydog-edge:hover .vue-flow__edge-path,
.vue-flow__edge.icydog-edge.icydog-edge-active .vue-flow__edge-path {
  stroke: var(--icydog-edge-active) !important;
  stroke-width: 3px !important;
  filter: var(--icydog-edge-glow);
}
:root {
  --icydog-edge-active: #2dd4bf;
  --icydog-edge-glow:
    drop-shadow(0 0 2px #5eead4) drop-shadow(0 0 6px #5eead4)
    drop-shadow(0 0 14px rgb(153 246 228 / 0.75));
}
html.dark {
  --icydog-edge-active: #14b8a6;
  --icydog-edge-glow: drop-shadow(0 0 5px #14b8a6);
}
.vue-flow__handle.icydog-tail-handle {
  width: 20px;
  height: 20px;
  border: none;
  background: transparent;
  cursor: pointer;
}
.vue-flow__handle.icydog-tail-handle::after {
  content: "";
  position: absolute;
  inset: 4px;
  border-radius: 9999px;
  border: 2px solid var(--background);
  background: var(--muted-foreground);
  transition: inset 120ms ease, background-color 120ms ease;
}
.vue-flow__handle.icydog-tail-handle:hover::after,
.vue-flow__handle.icydog-tail-handle.connectingfrom::after {
  inset: 2px;
  background: var(--foreground);
}
.icydog-node {
  transition: border-color 150ms ease, box-shadow 150ms ease;
}
.icydog-node:hover:not(.ring-2),
.icydog-node.is-action-active:not(.ring-2) {
  border-color: color-mix(in oklab, var(--foreground) 30%, var(--border));
  box-shadow:
    0 0 0 1px color-mix(in oklab, var(--foreground) 12%, transparent),
    0 0 16px color-mix(in oklab, var(--foreground) 14%, transparent);
}
.vue-flow__handle.icydog-tail-handle:hover {
  cursor: pointer;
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
