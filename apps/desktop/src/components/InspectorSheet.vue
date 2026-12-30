<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { toast } from "vue-sonner";
import {
  ChevronDown,
  FileText,
  FolderOpen,
  Link2,
  Package,
  Pencil,
  RefreshCw,
  SlidersHorizontal,
  Trash2,
  Unplug,
  Wrench,
} from "@lucide/vue";
import {
  bindAgentConfig,
  checkPackageUpdate,
  deleteAgent,
  deleteConfig,
  deletePackage,
  getAgentPlugins,
  openAgentDir,
  renameConfig,
  setAgentPluginEnabled,
  setConfigSkillEnabled,
  unbindAgentConfig,
  type AgentNode,
  type AgentPlugin,
  type AgentPlugins,
  type ConfigNode,
  type PackageNode,
} from "@/api";
import { useGraphStore } from "@/stores/graph";
import { agentDisplayLabel, localizeError, openFolderLabel, t } from "@/lib/i18n";
import { agentStatusLabel, projectClientsLabel } from "@/lib/agentStatus";
import AgentLogo from "@/components/AgentLogo.vue";
import { Badge } from "@/components/ui/badge";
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
import { Separator } from "@/components/ui/separator";
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { Switch } from "@/components/ui/switch";

type NodeData =
  | { kind: "package"; item: PackageNode }
  | { kind: "config"; item: ConfigNode }
  | { kind: "agent"; item: AgentNode };

const store = useGraphStore();

const open = computed({
  get: () => store.selectedId !== null,
  set: (value: boolean) => {
    if (!value) store.clearSelection();
  },
});

const nodeData = computed<NodeData | null>(() => {
  const node = store.selectedNode;
  return node ? (node.data as NodeData) : null;
});

async function openWriteTarget() {
  if (!nodeData.value || nodeData.value.kind !== "agent") return;
  try {
    await openAgentDir(nodeData.value.item.id.replace("agent:", ""));
  } catch (err) {
    toast.error(localizeError(err));
  }
}

const confirmDelete = ref<{
  title: string;
  description: string;
  label: string;
  run: () => Promise<import("@/api").GraphSnapshot>;
  successMessage: string;
} | null>(null);
const deleting = ref(false);
const checkingUpdate = ref(false);
const togglingSkill = ref<string | null>(null);
const expandedSkills = ref<Record<string, boolean>>({});

function toggleSkillExpanded(name: string) {
  expandedSkills.value = { ...expandedSkills.value, [name]: !expandedSkills.value[name] };
}
const renameOpen = ref(false);
const renameValue = ref("");
const renaming = ref(false);

function openRenameConfig() {
  const data = nodeData.value;
  if (!data || data.kind !== "config") return;
  renameValue.value = data.item.name;
  renameOpen.value = true;
}

async function submitRenameConfig() {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || renaming.value) return;
  const next = renameValue.value.trim();
  if (!next) {
    toast.error(t("config.required"));
    return;
  }
  if (next === data.item.name) {
    renameOpen.value = false;
    return;
  }
  renaming.value = true;
  try {
    const ok = await store.runAction(
      () => renameConfig(data.item.name, next),
      t("inspector.renamedConfig", { name: next }),
    );
    if (ok) {
      renameOpen.value = false;
      store.selectNode(`cfg:${next}`);
    }
  } finally {
    renaming.value = false;
  }
}

const configPackage = computed<PackageNode | null>(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return null;
  return store.snapshot.packages.find((pkg) => pkg.name === data.item.package) ?? null;
});

const configSkills = computed(() => {
  const data = nodeData.value;
  const pkg = configPackage.value;
  if (!data || data.kind !== "config" || !pkg || pkg.kind !== "skill") return [];
  const disabled = new Set(data.item.disabledSkills ?? []);
  return (pkg.skillNames ?? []).map((name) => ({
    name,
    description: pkg.skillDescriptions?.[name] ?? "",
    enabled: !disabled.has(name),
  }));
});

const enabledSkillCount = computed(
  () => configSkills.value.filter((skill) => skill.enabled).length,
);

const boundAgents = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return [];
  return store.snapshot.agents.filter(
    (a) => a.scope === "global" && a.configs.includes(data.item.name),
  );
});

const boundProjects = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return [];
  return store.snapshot.agents.filter(
    (a) => a.scope === "project" && a.configs.includes(data.item.name),
  );
});

const boundCount = computed(() => boundAgents.value.length + boundProjects.value.length);

const agentBoundConfigs = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "agent" || !store.snapshot) return [];
  return data.item.configs
    .map((name) => store.snapshot?.configs.find((c) => c.name === name))
    .filter((c): c is ConfigNode => Boolean(c));
});

const agentBindableConfigs = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "agent" || !store.snapshot) return [];
  const boundNames = new Set(data.item.configs);
  const boundPackages = new Set(agentBoundConfigs.value.map((c) => c.package));
  return store.snapshot.configs.filter(
    (c) => !boundNames.has(c.name) && !boundPackages.has(c.package),
  );
});

function groupConfigsByKind(configs: ConfigNode[]) {
  return (["mcp", "skill"] as const).map((kind) => ({
    key: kind,
    items: configs.filter((c) => c.packageKind === kind),
  }));
}

const boundConfigGroups = computed(() => groupConfigsByKind(agentBoundConfigs.value));
const bindableConfigGroups = computed(() => groupConfigsByKind(agentBindableConfigs.value));

const deleteButtonLabel = computed(() => {
  const data = nodeData.value;
  if (!data) return t("inspector.delete");
  switch (data.kind) {
    case "package":
      return t("inspector.deletePackage");
    case "config":
      return t("inspector.deleteConfig");
    default:
      return t("inspector.deleteAgent");
  }
});

function edgeEndpointLabel(id: string): string {
  if (!store.snapshot) return id;
  const pkg = store.snapshot.packages.find((p) => p.id === id);
  if (pkg) return t("inspector.edgePackage", { name: pkg.name });
  const cfg = store.snapshot.configs.find((c) => c.id === id);
  if (cfg) return t("inspector.edgeConfig", { name: cfg.name });
  const agent = store.snapshot.agents.find((a) => a.id === id);
  if (agent) return t("inspector.edgeAgent", { name: agentDisplayLabel(agent) });
  return id;
}

const selectedEdgeInfo = computed(() => {
  const edge = store.selectedEdge;
  if (!edge) return null;
  return {
    ...edge,
    sourceLabel: edgeEndpointLabel(edge.source),
    targetLabel: edgeEndpointLabel(edge.target),
  };
});

function askDelete() {
  const data = nodeData.value;
  if (!data) return;
  if (data.kind === "package") {
    confirmDelete.value = {
      title: t("inspector.packageDeleteTitle", { name: data.item.name }),
      description: t("inspector.packageDeleteDescription"),
      label: t("inspector.deletePackage"),
      run: () => deletePackage(data.item.name),
      successMessage: t("inspector.deletedPackage", { name: data.item.name }),
    };
  } else if (data.kind === "config") {
    confirmDelete.value = {
      title: t("inspector.configDeleteTitle", { name: data.item.name }),
      description: t("inspector.configDeleteDescription"),
      label: t("inspector.deleteConfig"),
      run: () => deleteConfig(data.item.name),
      successMessage: t("inspector.deletedConfig", { name: data.item.name }),
    };
  } else {
    const label = agentDisplayLabel(data.item);
    confirmDelete.value = {
      title: t("inspector.agentDeleteTitle", { label }),
      description: t(
        data.item.scope === "global"
          ? "inspector.agentDeleteDescriptionGlobal"
          : "inspector.agentDeleteDescription",
      ),
      label: t("inspector.deleteAgent"),
      run: () => deleteAgent(data.item.id.replace("agent:", "")),
      successMessage: t("inspector.deletedAgent", { label }),
    };
  }
}

async function confirmDeletion() {
  const pending = confirmDelete.value;
  if (!pending) return;
  deleting.value = true;
  const ok = await store.runAction(pending.run, pending.successMessage);
  deleting.value = false;
  if (ok) {
    confirmDelete.value = null;
    store.clearSelection();
  }
}

async function toggleSelectedConfig(enabled: boolean) {
  const data = nodeData.value;
  if (!data || data.kind !== "config") return;
  await store.toggleConfig(data.item, enabled);
}

async function toggleConfigSkill(skill: string, enabled: boolean) {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || togglingSkill.value) return;
  togglingSkill.value = skill;
  await store.runAction(
    () => setConfigSkillEnabled(data.item.name, skill, enabled),
    t(enabled ? "config.skillEnabledToast" : "config.skillDisabledToast", { name: skill }),
  );
  togglingSkill.value = null;
}

async function bindConfigToAgent(agentId: string, config: string) {
  await store.runAction(() => bindAgentConfig(agentId, config), t("toast.bound"), { agentId });
}

async function unbindConfig(agentId: string, config: string) {
  await store.runAction(() => unbindAgentConfig(agentId, config), t("toast.unbound"));
}

const selectedAgentId = computed(() => {
  const data = nodeData.value;
  return data && data.kind === "agent" ? data.item.id.replace("agent:", "") : null;
});
const agentPlugins = ref<AgentPlugins | null>(null);
const writingPluginsFor = ref<string | null>(null);
const pendingPluginReads = reactive(new Set<string>());
const loadingPlugins = computed(() => !!selectedAgentId.value && pendingPluginReads.has(selectedAgentId.value));
const pluginError = ref("");
const pluginQuery = ref("");
const isCodex = computed(() => selectedAgentId.value === "codex:global");
const hasPluginSwitches = computed(() => agentPlugins.value?.plugins.some((plugin) => !plugin.readOnly));
const visiblePlugins = computed(() => {
  const plugins = agentPlugins.value?.plugins ?? [];
  const query = pluginQuery.value.trim().toLowerCase();
  if (!query) return plugins;
  return plugins.filter(({ name, id }) =>
    name.toLowerCase().includes(query) || id.toLowerCase().includes(query),
  );
});
const pluginCount = computed(() => {
  const total = agentPlugins.value?.plugins.length ?? 0;
  if (agentPlugins.value?.partial && !total) return t("inspector.pluginCountUnknown");
  const count = pluginQuery.value.trim() ? `${visiblePlugins.value.length} / ${total}` : total;
  return agentPlugins.value?.partial ? t("inspector.partialPluginCount", { count }) : count;
});
const pluginIssue = computed(() => {
  const issue = agentPlugins.value?.accountIssue;
  return issue ? t(`inspector.pluginIssue.${issue}`) : t("inspector.codexPluginsPartial");
});

async function loadPlugins() {
  const agentId = selectedAgentId.value;
  // A pending read or write already returns this agent's list if the drawer reopens.
  if (!agentId || pendingPluginReads.has(agentId) || writingPluginsFor.value === agentId) return;
  pendingPluginReads.add(agentId);
  pluginError.value = "";
  try {
    const result = await getAgentPlugins(agentId);
    if (selectedAgentId.value === agentId) agentPlugins.value = result;
  } catch (err) {
    if (selectedAgentId.value === agentId) {
      agentPlugins.value = null;
      pluginError.value = localizeError(err);
    }
  } finally {
    pendingPluginReads.delete(agentId);
  }
}
watch(selectedAgentId, () => {
  agentPlugins.value = null;
  pluginError.value = "";
  pluginQuery.value = "";
  void loadPlugins();
}, { immediate: true });

async function toggleAgentPlugin(plugin: AgentPlugin, enabled: boolean) {
  const agentId = selectedAgentId.value;
  if (!agentId || plugin.readOnly || loadingPlugins.value || writingPluginsFor.value || !store.beginAction()) return;
  writingPluginsFor.value = agentId;
  try {
    const result = await setAgentPluginEnabled(agentId, plugin.id, enabled);
    if (selectedAgentId.value === agentId) {
      // A Codex switch writes and reads back local settings only. Keep the
      // account snapshot without another network call during a local edit.
      const current = agentPlugins.value;
      if (isCodex.value && result.partial && current) {
        const remote = current.plugins.filter((item) => item.readOnly);
        result.plugins = [...result.plugins, ...remote].sort((a, b) =>
          a.name.localeCompare(b.name) || a.id.localeCompare(b.id),
        );
        result.partial = current.partial;
        result.accountIssue = current.accountIssue;
      }
      agentPlugins.value = result;
    }
    if (!result.plugins.some((p) => p.id === plugin.id && p.enabled === enabled)) {
      toast.error(t("inspector.pluginUnconfirmed"));
      return;
    }
    toast.success(
      t(enabled ? "inspector.pluginEnabledToast" : "inspector.pluginDisabledToast", {
        name: plugin.name,
      }),
    );
  } catch (err) {
    toast.error(localizeError(err));
    if (selectedAgentId.value === agentId) agentPlugins.value = null;
  } finally {
    writingPluginsFor.value = null;
    store.endAction();
    if (selectedAgentId.value === agentId && !agentPlugins.value) void loadPlugins();
  }
}

async function checkPackageUpdateAction() {
  const data = nodeData.value;
  if (!data || data.kind !== "package" || checkingUpdate.value) return;
  const name = data.item.name;
  if (data.item.canUpdate === false || !store.beginAction(t("package.updating", { name }))) return;
  checkingUpdate.value = true;
  try {
    const outcome = await checkPackageUpdate(name);
    store.applySnapshot(outcome.snapshot);
    if (outcome.snapshot.applyErrors?.length) return;
    if (outcome.updated) {
      toast.success(t("package.updatedToast", { name }));
    } else {
      toast.info(t("package.latestToast", { name }));
    }
  } catch (err) {
    toast.error(localizeError(err));
  } finally {
    checkingUpdate.value = false;
    store.endAction();
  }
}

async function removeApplyEdge() {
  const edge = selectedEdgeInfo.value;
  if (!edge) return;
  const config = edge.source.startsWith("cfg:") ? edge.source.slice(4) : "";
  const agent = edge.target.startsWith("agent:") ? edge.target.slice(6) : "";
  if (!config || !agent) return;
  const ok = await store.runAction(() => unbindAgentConfig(agent, config), t("toast.unbound"));
  if (ok && selectedEdgeInfo.value?.id === edge.id) store.clearSelection();
}
</script>

<template>
  <Sheet v-model:open="open">
    <SheetContent
      side="right"
      class="w-[460px] gap-0 overflow-y-auto p-0 sm:max-w-[460px]"
    >
      <template v-if="nodeData">
        <SheetHeader class="border-b border-border p-5">
          <div class="flex items-center gap-2">
            <template v-if="nodeData.kind === 'package'">
              <Package v-if="nodeData.item.kind === 'skill'" class="size-4" />
              <Wrench v-else class="size-4" />
            </template>
            <SlidersHorizontal v-else-if="nodeData.kind === 'config'" class="size-4" />
            <template v-else>
              <AgentLogo
                :client="nodeData.item.client"
                :scope="nodeData.item.scope"
                class="size-4"
              />
            </template>
            <SheetTitle class="text-base">
              <template v-if="nodeData.kind === 'package'">{{ nodeData.item.name }}</template>
              <template v-else-if="nodeData.kind === 'config'">{{ nodeData.item.name }}</template>
              <template v-else>
                {{
                  nodeData.item.scope === "global"
                    ? nodeData.item.clientLabel
                    : agentDisplayLabel(nodeData.item)
                }}
              </template>
            </SheetTitle>
            <Button
              v-if="nodeData.kind === 'config' && nodeData.item.packageKind !== 'mcp'"
              type="button"
              variant="ghost"
              size="icon-xs"
              :aria-label="t('inspector.renameConfig')"
              :title="t('inspector.renameConfig')"
              @click="openRenameConfig"
            >
              <Pencil class="size-3" />
            </Button>
            <Badge v-if="nodeData.kind === 'package'" variant="outline">
              {{ nodeData.item.kind === "skill" ? "skill" : "MCP" }}
            </Badge>
          </div>
          <SheetDescription>
            <template v-if="nodeData.kind === 'package'">{{ nodeData.item.sourceLabel }}</template>
            <template v-else-if="nodeData.kind === 'config'">
              {{ t("inspector.packageFor", { name: nodeData.item.package }) }}
            </template>
            <template v-else>
              {{
                nodeData.item.scope === "global"
                  ? t("scope.globalAgent", { client: nodeData.item.clientLabel })
                  : t("scope.projectAgent", {
                      folder: nodeData.item.target || t("scope.project"),
                    })
              }}
            </template>
          </SheetDescription>
        </SheetHeader>

        <div class="flex flex-1 flex-col gap-5 p-5">
          <!-- Package -->
          <template v-if="nodeData.kind === 'package'">
            <div class="flex flex-wrap items-center gap-2">
              <Badge v-if="nodeData.item.skillNames?.length > 1" variant="secondary">
                {{ t("package.skillsCount", { count: nodeData.item.skillNames.length }) }}
              </Badge>
              <Button
                size="xs"
                variant="outline"
                v-if="nodeData.item.canUpdate !== false"
                :disabled="checkingUpdate || store.busy || store.loading"
                @click="checkPackageUpdateAction"
              >
                <RefreshCw class="size-3" :class="checkingUpdate && 'animate-spin'" />
                {{ checkingUpdate ? t("package.checking") : t("package.checkUpdate") }}
              </Button>
            </div>
            <div v-if="nodeData.item.skillNames?.length > 1" class="space-y-1.5">
              <div class="text-xs font-medium text-muted-foreground">{{ t("package.includesSkills") }}</div>
              <div class="flex flex-wrap gap-1.5">
                <Badge
                  v-for="name in nodeData.item.skillNames"
                  :key="name"
                  variant="outline"
                  class="font-mono text-[10px]"
                >
                  {{ name }}
                </Badge>
              </div>
            </div>
            <div class="space-y-1.5">
              <div class="text-xs font-medium text-muted-foreground">{{ t("package.version") }}</div>
              <div class="break-all rounded-md bg-muted px-3 py-2 font-mono text-[11px]">
                {{ nodeData.item.digest }}
              </div>
            </div>
            <div v-if="nodeData.item.commit" class="space-y-1.5">
              <div class="text-xs font-medium text-muted-foreground">{{ t("package.commit") }}</div>
              <div class="break-all rounded-md bg-muted px-3 py-2 font-mono text-[11px]">
                {{ nodeData.item.commit }}
              </div>
            </div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              {{ t(nodeData.item.canUpdate === false ? "package.noUpdate" : "package.updateHint") }}
            </p>
          </template>

          <!-- Config -->
          <template v-else-if="nodeData.kind === 'config'">
            <div class="flex items-center justify-between rounded-md border border-border px-3 py-2.5">
              <div>
                <div class="text-sm font-medium">{{ t("inspector.enableConfig") }}</div>
                <div class="text-xs text-muted-foreground">
                  {{ t("inspector.enableConfigDescription") }}
                </div>
              </div>
              <Switch
                :model-value="nodeData.item.enabled"
                :disabled="store.busy || store.loading"
                @update:model-value="toggleSelectedConfig"
              />
            </div>

            <p v-if="nodeData.item.packageKind === 'mcp'" class="text-xs leading-relaxed text-muted-foreground">
              {{ t("config.mcpReload") }}
            </p>
            <div v-if="configSkills.length > 0" class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.skills") }}</div>
                <span class="text-[11px] tabular-nums text-muted-foreground">
                  {{ enabledSkillCount }} / {{ configSkills.length }}
                </span>
              </div>
              <div class="divide-y divide-border rounded-md border border-border">
                <div
                  v-for="skill in configSkills"
                  :key="skill.name"
                  class="flex items-start justify-between gap-3 px-3 py-2.5"
                >
                  <div class="flex min-w-0 items-start gap-2">
                    <FileText class="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                    <div class="min-w-0">
                      <button
                        type="button"
                        class="flex w-full cursor-pointer items-center gap-1 text-left"
                        :aria-expanded="!!expandedSkills[skill.name]"
                        @click="toggleSkillExpanded(skill.name)"
                      >
                        <span class="truncate font-mono text-xs font-medium">{{ skill.name }}</span>
                        <ChevronDown
                          v-if="skill.description"
                          class="size-3 shrink-0 text-muted-foreground transition-transform"
                          :class="expandedSkills[skill.name] && 'rotate-180'"
                        />
                      </button>
                      <div
                        v-if="skill.description"
                        class="mt-0.5 text-[11px] leading-relaxed text-muted-foreground"
                        :class="!expandedSkills[skill.name] && 'line-clamp-2'"
                      >
                        {{ skill.description }}
                      </div>
                    </div>
                  </div>
                  <Switch
                    :model-value="skill.enabled"
                    :disabled="togglingSkill !== null"
                    :aria-label="skill.name"
                    @update:model-value="(value: boolean) => toggleConfigSkill(skill.name, value)"
                  />
                </div>
              </div>
            </div>

            <Separator />

            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.boundAgents") }}</div>
                <Badge variant="secondary">{{ boundAgents.length }}</Badge>
              </div>
              <div
                v-for="agent in boundAgents"
                :key="agent.id"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
              >
                <div class="min-w-0">
                  <div class="truncate text-sm">{{ agentDisplayLabel(agent) }}</div>
                  <div class="truncate text-[11px] text-muted-foreground">
                    {{ agent.target || t("scope.global") }}
                  </div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  @click="unbindConfig(agent.id.replace('agent:', ''), nodeData.item.name)"
                >
                  <Unplug class="size-3" /> {{ t("inspector.unbind") }}
                </Button>
              </div>
              <div
                v-if="boundAgents.length === 0"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                {{ t("inspector.noBoundAgents") }}
              </div>
            </div>

            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.boundProjects") }}</div>
                <Badge variant="secondary">{{ boundProjects.length }}</Badge>
              </div>
              <div
                v-for="project in boundProjects"
                :key="project.id"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
              >
                <div class="min-w-0">
                  <div class="truncate text-sm">{{ agentDisplayLabel(project) }}</div>
                  <div class="truncate text-[11px] text-muted-foreground">
                    {{ project.target }}
                  </div>
                  <div class="text-[11px]" :class="project.status === 'pending' ? 'text-amber-700 dark:text-amber-400' : 'text-muted-foreground'">
                    {{ projectClientsLabel(project) }}
                  </div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  @click="unbindConfig(project.id.replace('agent:', ''), nodeData.item.name)"
                >
                  <Unplug class="size-3" /> {{ t("inspector.unbind") }}
                </Button>
              </div>
              <div
                v-if="boundProjects.length === 0"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                {{ t("inspector.noBoundProjects") }}
              </div>
            </div>

            <p v-if="boundCount > 0" class="text-[11px] text-muted-foreground">
              {{ t("inspector.unbindBeforeDelete", { count: boundCount }) }}
            </p>
          </template>

          <!-- Agent -->
          <template v-else-if="nodeData.kind === 'agent'">
            <div class="flex items-center justify-between rounded-md border border-border px-3 py-2.5">
              <div>
                <div class="text-sm font-medium">{{ t("inspector.status") }}</div>
                <div v-if="nodeData.item.message && nodeData.item.status !== 'pending'" class="text-xs text-muted-foreground">
                  {{ localizeError(nodeData.item.message) }}
                </div>
              </div>
              <Badge
                :variant="nodeData.item.status === 'conflict' ? 'destructive' : 'secondary'"
                :class="{ 'text-amber-700 dark:text-amber-400': nodeData.item.status === 'pending' }"
              >
                {{ agentStatusLabel(nodeData.item) }}
              </Badge>
            </div>
            <div class="space-y-1">
              <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.writeTarget") }}</div>
              <div class="flex items-center gap-2 rounded-md bg-muted px-3 py-2">
                <div class="min-w-0 flex-1 break-all font-mono text-[11px]">
                  {{ nodeData.item.writeTarget || nodeData.item.target || t("inspector.globalTargetDefault") }}
                </div>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-xs"
                  class="shrink-0"
                  :aria-label="openFolderLabel()"
                  :title="openFolderLabel()"
                  @click="openWriteTarget"
                >
                  <FolderOpen class="size-3.5" />
                </Button>
              </div>
              <div v-if="nodeData.item.scope === 'project'" class="space-y-1 text-[11px] leading-relaxed text-muted-foreground">
                <p v-if="nodeData.item.projectClients?.length" class="font-medium text-foreground">
                  {{ t("inspector.projectClients", { clients: projectClientsLabel(nodeData.item) }) }}
                </p>
                <p v-else-if="nodeData.item.status === 'pending' || nodeData.item.status === 'empty'">
                  {{ t("project.activationHint") }}
                </p>
              </div>
            </div>

            <Separator />

            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.boundConfigs") }}</div>
                <Badge variant="secondary">{{ agentBoundConfigs.length }}</Badge>
              </div>
              <div
                v-if="agentBoundConfigs.length === 0"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                {{ t("inspector.noBoundConfigs") }}
              </div>
              <template v-for="group in boundConfigGroups" :key="group.key">
                <template v-if="group.items.length > 0">
                  <div class="flex items-center gap-1.5 pt-1 text-[11px] font-medium text-muted-foreground">
                    <span>{{ t(`kind.${group.key}`) }}</span>
                    <Badge variant="outline" class="h-4 px-1.5 text-[10px]">{{ group.items.length }}</Badge>
                  </div>
                  <div
                    v-for="cfg in group.items"
                    :key="cfg.name"
                    class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
                  >
                    <div class="min-w-0">
                      <div class="truncate text-sm">{{ cfg.name }}</div>
                      <div class="truncate text-[11px] text-muted-foreground">
                        {{ cfg.package }}
                        {{ cfg.enabled ? "" : ` · ${t("status.disabled")}` }}
                      </div>
                    </div>
                    <Button
                      size="xs"
                      variant="outline"
                      @click="unbindConfig(nodeData.item.id.replace('agent:', ''), cfg.name)"
                    >
                      <Unplug class="size-3" /> {{ t("inspector.unbind") }}
                    </Button>
                  </div>
                </template>
              </template>
            </div>

            <Separator />
            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.plugins") }}</div>
                <Badge v-if="agentPlugins?.supported" variant="secondary" aria-live="polite">{{ pluginCount }}</Badge>
              </div>
              <template v-if="agentPlugins?.supported">
                <div v-if="agentPlugins.partial" class="space-y-2 rounded-md border border-border bg-muted/40 p-3">
                  <p v-if="!loadingPlugins" role="status" class="text-xs leading-relaxed">{{ pluginIssue }}</p>
                  <Button v-if="agentPlugins.accountIssue !== 'isolated'" type="button" size="xs" variant="outline" :disabled="loadingPlugins || store.busy" @click="loadPlugins">
                    <RefreshCw class="size-3" :class="{ 'animate-spin': loadingPlugins }" aria-hidden="true" />
                    {{ t(loadingPlugins ? "inspector.loadingPlugins" : "inspector.pluginRetry") }}
                  </Button>
                </div>
                <p v-if="hasPluginSwitches" class="text-xs leading-relaxed text-muted-foreground">
                  {{ t(isCodex ? "inspector.codexPluginsHint" : "inspector.pluginsHint") }}
                </p>
                <Input
                  v-if="agentPlugins.plugins.length > 4 || pluginQuery"
                  v-model="pluginQuery"
                  type="search"
                  class="h-8 text-xs"
                  :aria-label="t('inspector.pluginSearch')"
                  :placeholder="t('inspector.pluginSearch')"
                />
                <div
                  v-if="!agentPlugins.partial && agentPlugins.plugins.length === 0"
                  class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
                >
                  {{ t(isCodex ? "inspector.noCodexPlugins" : "inspector.noPlugins") }}
                </div>
                <p v-else-if="pluginQuery.trim() && !visiblePlugins.length" class="py-2 text-xs text-muted-foreground">
                  {{ t("inspector.pluginNoMatch") }}
                </p>
                <div
                  v-for="plugin in visiblePlugins"
                  :key="plugin.id"
                  class="flex items-center justify-between gap-1 rounded-md border border-border px-3 py-2"
                >
                  <div class="min-w-0 flex-1">
                    <div class="truncate text-sm" :title="plugin.name">
                      {{ plugin.name }}
                      <span v-if="plugin.version" class="text-[11px] text-muted-foreground">v{{ plugin.version }}</span>
                    </div>
                    <div class="truncate text-[11px] text-muted-foreground" :title="plugin.id">{{ plugin.id }}</div>
                    <div v-if="plugin.description" class="line-clamp-2 text-[11px] text-muted-foreground">
                      {{ plugin.description }}
                    </div>
                  </div>
                  <div v-if="plugin.readOnly" class="flex shrink-0 flex-col items-end gap-1">
                    <Badge :variant="plugin.enabled ? 'secondary' : 'outline'">
                      {{ t(plugin.enabled ? "status.enabled" : "status.disabled") }}
                    </Badge>
                    <span class="text-[11px] text-muted-foreground">{{ t("inspector.codexPluginManaged") }}</span>
                  </div>
                  <Switch
                    v-else
                    :model-value="plugin.enabled"
                    :disabled="store.busy || loadingPlugins || writingPluginsFor !== null"
                    :aria-label="plugin.id"
                    @update:model-value="(value: boolean) => toggleAgentPlugin(plugin, value)"
                  />
                </div>
              </template>
              <div
                v-else-if="agentPlugins"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                {{ t("inspector.pluginsUnsupported") }}
              </div>
              <div v-else-if="pluginError" role="alert" class="space-y-2 rounded-md border p-3">
                <p class="break-words text-xs text-destructive">{{ pluginError }}</p>
                <Button size="sm" variant="outline" @click="loadPlugins">
                  {{ t("inspector.pluginRetry") }}
                </Button>
              </div>
              <p v-else role="status" class="text-xs text-muted-foreground">{{ t("inspector.loadingPlugins") }}</p>
            </div>

            <div v-if="agentBindableConfigs.length > 0" class="space-y-2">
              <div class="text-xs font-medium text-muted-foreground">{{ t("inspector.bindConfigs") }}</div>
              <template v-for="group in bindableConfigGroups" :key="group.key">
                <template v-if="group.items.length > 0">
                  <div class="pt-1 text-[11px] font-medium text-muted-foreground">
                    {{ t(`kind.${group.key}`) }}
                  </div>
                  <div
                    v-for="cfg in group.items"
                    :key="cfg.id"
                    class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
                  >
                    <div class="min-w-0">
                      <div class="truncate text-sm">{{ cfg.name }}</div>
                      <div class="truncate text-[11px] text-muted-foreground">
                        {{ cfg.package }}
                      </div>
                    </div>
                    <Button
                      size="xs"
                      variant="outline"
                      @click="bindConfigToAgent(nodeData.item.id.replace('agent:', ''), cfg.name)"
                    >
                      <Link2 class="size-3" /> {{ t("inspector.bind") }}
                    </Button>
                  </div>
                </template>
              </template>
            </div>
          </template>
        </div>
        <div class="sticky bottom-0 mt-auto border-t border-border bg-popover p-5">
          <Button type="button" variant="destructive" size="sm" class="w-full" @click="askDelete">
            <Trash2 class="size-3.5" /> {{ deleteButtonLabel }}
          </Button>
        </div>
      </template>

      <template v-else-if="selectedEdgeInfo">
        <SheetHeader class="border-b border-border p-5">
          <div class="flex items-center gap-2">
            <Link2 class="size-4" />
            <SheetTitle class="text-base">{{ t("inspector.edge") }}</SheetTitle>
          </div>
          <SheetDescription>
            {{ selectedEdgeInfo.sourceLabel }} → {{ selectedEdgeInfo.targetLabel }}
          </SheetDescription>
        </SheetHeader>
        <div class="space-y-4 p-5">
          <div class="flex items-center gap-2">
            <Badge variant="outline">{{ selectedEdgeInfo.kind }}</Badge>
            <span class="text-xs text-muted-foreground">
              {{
                selectedEdgeInfo.kind === "select"
                  ? t("inspector.edgeSelect")
                  : t("inspector.edgeApply")
              }}
            </span>
          </div>
          <Button
            v-if="selectedEdgeInfo.kind === 'apply'"
            variant="destructive"
            size="sm"
            @click="removeApplyEdge"
          >
            <Unplug class="size-3.5" /> {{ t("inspector.removeBinding") }}
          </Button>
        </div>
      </template>
    </SheetContent>
  </Sheet>

  <Dialog
    :open="renameOpen"
    @update:open="(navOpen: boolean) => { if (!navOpen && !renaming) renameOpen = false }"
  >
    <DialogContent class="sm:max-w-sm">
      <DialogHeader>
        <DialogTitle>{{ t("inspector.renameConfigTitle") }}</DialogTitle>
        <DialogDescription>{{ t("inspector.renameConfigDescription") }}</DialogDescription>
      </DialogHeader>
      <Input
        v-model="renameValue"
        :placeholder="t('config.namePlaceholder')"
        @keydown.enter="submitRenameConfig"
      />
      <DialogFooter>
        <Button
          type="button"
          variant="outline"
          size="sm"
          :disabled="renaming"
          @click="renameOpen = false"
        >
          {{ t("inspector.cancel") }}
        </Button>
        <Button type="button" size="sm" :disabled="renaming" @click="submitRenameConfig">
          {{ renaming ? t("inspector.saving") : t("inspector.save") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>

  <Dialog
    :open="confirmDelete !== null"
    @update:open="(navOpen: boolean) => { if (!navOpen && !deleting) confirmDelete = null }"
  >
    <DialogContent class="sm:max-w-md">
      <DialogHeader>
        <DialogTitle>{{ confirmDelete?.title }}</DialogTitle>
        <DialogDescription>{{ confirmDelete?.description }}</DialogDescription>
      </DialogHeader>
      <DialogFooter>
        <Button
          type="button"
          variant="outline"
          size="sm"
          :disabled="deleting"
          @click="confirmDelete = null"
        >
          {{ t("inspector.cancel") }}
        </Button>
        <Button
          type="button"
          variant="destructive"
          size="sm"
          :disabled="deleting"
          @click="confirmDeletion"
        >
          {{ deleting ? t("inspector.deleting") : (confirmDelete?.label ?? t("inspector.delete")) }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
