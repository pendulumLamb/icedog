<script setup lang="ts">
import { computed, ref } from "vue";
import { toast } from "vue-sonner";
import {
  Bot,
  Link2,
  Package,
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
  setConfigEnabled,
  unbindAgentConfig,
  type AgentNode,
  type ConfigNode,
  type PackageNode,
} from "@/api";
import { useGraphStore } from "@/stores/graph";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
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

const confirmDelete = ref<{
  title: string;
  description: string;
  label: string;
  run: () => Promise<import("@/api").GraphSnapshot>;
  successMessage: string;
} | null>(null);
const deleting = ref(false);
const checkingUpdate = ref(false);

const boundAgents = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return [];
  return store.snapshot.agents.filter((a) => a.configs.includes(data.item.name));
});

const bindableAgents = computed(() => {
  const data = nodeData.value;
  if (!data || data.kind !== "config" || !store.snapshot) return [];
  return store.snapshot.agents.filter((agent) => {
    if (agent.configs.includes(data.item.name)) return false;
    return !agent.configs.some((cfgName) => {
      const cfg = store.snapshot?.configs.find((c) => c.name === cfgName);
      return cfg?.package === data.item.package;
    });
  });
});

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

const deleteButtonLabel = computed(() => {
  const data = nodeData.value;
  if (!data) return "删除";
  switch (data.kind) {
    case "package":
      return "删除包";
    case "config":
      return "删除配置";
    default:
      return "删除 Agent";
  }
});

function edgeEndpointLabel(id: string): string {
  if (!store.snapshot) return id;
  const pkg = store.snapshot.packages.find((p) => p.id === id);
  if (pkg) return `包 ${pkg.name}`;
  const cfg = store.snapshot.configs.find((c) => c.id === id);
  if (cfg) return `配置 ${cfg.name}`;
  const agent = store.snapshot.agents.find((a) => a.id === id);
  if (agent) return `Agent ${agent.label}`;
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
      title: `删除包 ${data.item.name}？`,
      description: "将删除该包及其本地快照；如果仍有配置引用它，删除会被拒绝。",
      label: "删除包",
      run: () => deletePackage(data.item.name),
      successMessage: `已删除包 ${data.item.name}`,
    };
  } else if (data.kind === "config") {
    confirmDelete.value = {
      title: `删除配置 ${data.item.name}？`,
      description: "将删除这个原子配置；如果仍绑定在 Agent 上，删除前需要先解绑。",
      label: "删除配置",
      run: () => deleteConfig(data.item.name),
      successMessage: `已删除配置 ${data.item.name}`,
    };
  } else {
    confirmDelete.value = {
      title: `删除 Agent ${data.item.label}？`,
      description:
        data.item.scope === "global"
          ? "将清理该 Agent 中由 icedog 写入的托管内容并移除节点；全局 Agent 删除后不会自动再次出现。"
          : "将清理该 Agent 中由 icedog 写入的托管内容并移除节点。",
      label: "删除 Agent",
      run: () => deleteAgent(data.item.id.replace("agent:", "")),
      successMessage: `已删除 Agent ${data.item.label}`,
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
  await store.runAction(
    () => setConfigEnabled(data.item.name, enabled),
    enabled ? `已启用配置 ${data.item.name}` : `已停用配置 ${data.item.name}`,
  );
}

async function bindConfigToAgent(agentId: string, config: string) {
  await store.runAction(() => bindAgentConfig(agentId, config), "已绑定");
}

async function unbindConfig(agentId: string, config: string) {
  await store.runAction(() => unbindAgentConfig(agentId, config), "已解除绑定");
}

async function checkPackageUpdateAction() {
  const data = nodeData.value;
  if (!data || data.kind !== "package" || checkingUpdate.value) return;
  const name = data.item.name;
  checkingUpdate.value = true;
  try {
    const outcome = await checkPackageUpdate(name);
    store.applySnapshot(outcome.snapshot);
    if (outcome.updated) {
      toast.success(`已更新到最新版：${name}`);
    } else {
      toast.info(`已经是最新版：${name}`);
    }
  } catch (err) {
    toast.error(err instanceof Error ? err.message : String(err));
  } finally {
    checkingUpdate.value = false;
  }
}

async function removeApplyEdge() {
  const edge = selectedEdgeInfo.value;
  if (!edge) return;
  const config = edge.source.startsWith("cfg:") ? edge.source.slice(4) : "";
  const agent = edge.target.startsWith("agent:") ? edge.target.slice(6) : "";
  if (!config || !agent) return;
  await store.runAction(() => unbindAgentConfig(agent, config), "已解除绑定");
  store.clearSelection();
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
            <Bot v-else class="size-4" />
            <SheetTitle class="text-base">
              <template v-if="nodeData.kind === 'package'">{{ nodeData.item.name }}</template>
              <template v-else-if="nodeData.kind === 'config'">{{ nodeData.item.name }}</template>
              <template v-else>{{ nodeData.item.label }}</template>
            </SheetTitle>
            <Badge v-if="nodeData.kind === 'package'" variant="outline">
              {{ nodeData.item.kind === "skill" ? "skill" : "MCP" }}
            </Badge>
          </div>
          <SheetDescription>
            <template v-if="nodeData.kind === 'package'">{{ nodeData.item.sourceLabel }}</template>
            <template v-else-if="nodeData.kind === 'config'">
              对应包：{{ nodeData.item.package }}
            </template>
            <template v-else>
              {{ nodeData.item.clientLabel }} ·
              {{ nodeData.item.scope === "global" ? "全局" : nodeData.item.target }}
            </template>
          </SheetDescription>
        </SheetHeader>

        <div class="flex flex-1 flex-col gap-5 p-5">
          <!-- Package -->
          <template v-if="nodeData.kind === 'package'">
            <div class="flex flex-wrap items-center gap-2">
              <Badge v-if="nodeData.item.skillNames?.length > 1" variant="secondary">
                {{ nodeData.item.skillNames.length }} 个 skill
              </Badge>
              <Button
                size="xs"
                variant="outline"
                :disabled="checkingUpdate"
                @click="checkPackageUpdateAction"
              >
                <RefreshCw class="size-3" :class="checkingUpdate && 'animate-spin'" />
                {{ checkingUpdate ? "检查中…" : "检查更新" }}
              </Button>
            </div>
            <div v-if="nodeData.item.skillNames?.length > 1" class="space-y-1.5">
              <div class="text-xs font-medium text-muted-foreground">包含的 skill</div>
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
              <div class="text-xs font-medium text-muted-foreground">版本</div>
              <div class="break-all rounded-md bg-muted px-3 py-2 font-mono text-[11px]">
                {{ nodeData.item.digest }}
              </div>
            </div>
            <div v-if="nodeData.item.commit" class="space-y-1.5">
              <div class="text-xs font-medium text-muted-foreground">提交</div>
              <div class="break-all rounded-md bg-muted px-3 py-2 font-mono text-[11px]">
                {{ nodeData.item.commit }}
              </div>
            </div>
            <p class="text-xs leading-relaxed text-muted-foreground">
              点击“检查更新”会从来源重新获取内容并替换现有快照，已绑定的 Agent 会自动更新。
            </p>
          </template>

          <!-- Config -->
          <template v-else-if="nodeData.kind === 'config'">
            <div class="flex items-center justify-between rounded-md border border-border px-3 py-2.5">
              <div>
                <div class="text-sm font-medium">启用此配置</div>
                <div class="text-xs text-muted-foreground">
                  停用后保留绑定关系，但会从各 Agent 清理已写入内容
                </div>
              </div>
              <Switch
                :model-value="nodeData.item.enabled"
                @update:model-value="toggleSelectedConfig"
              />
            </div>

            <Separator />

            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">绑定的 Agent</div>
                <Badge variant="secondary">{{ boundAgents.length }}</Badge>
              </div>
              <div
                v-for="agent in boundAgents"
                :key="agent.id"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
              >
                <div class="min-w-0">
                  <div class="truncate text-sm">{{ agent.label }}</div>
                  <div class="truncate text-[11px] text-muted-foreground">
                    {{ agent.target || "全局" }}
                  </div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  @click="unbindConfig(agent.id.replace('agent:', ''), nodeData.item.name)"
                >
                  <Unplug class="size-3" /> 解绑
                </Button>
              </div>
              <div
                v-if="boundAgents.length === 0"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                还没有绑定 Agent，可从节点尾巴拉线或在下方绑定
              </div>
            </div>

            <div v-if="bindableAgents.length > 0" class="space-y-2">
              <div class="text-xs font-medium text-muted-foreground">绑定到 Agent</div>
              <div
                v-for="agent in bindableAgents"
                :key="agent.id"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
              >
                <div class="min-w-0">
                  <div class="truncate text-sm">{{ agent.label }}</div>
                  <div class="font-mono text-[10px] text-muted-foreground">{{ agent.id }}</div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  @click="bindConfigToAgent(agent.id.replace('agent:', ''), nodeData.item.name)"
                >
                  <Link2 class="size-3" /> 绑定
                </Button>
              </div>
            </div>

            <p v-if="nodeData.item.agentCount > 0" class="text-[11px] text-muted-foreground">
              仍被 {{ nodeData.item.agentCount }} 个 Agent 绑定，解绑后才能删除。
            </p>
          </template>

          <!-- Agent -->
          <template v-else-if="nodeData.kind === 'agent'">
            <div class="flex items-center justify-between rounded-md border border-border px-3 py-2.5">
              <div>
                <div class="text-sm font-medium">状态</div>
                <div class="text-xs text-muted-foreground">
                  {{ nodeData.item.message || nodeData.item.status }}
                </div>
              </div>
              <Badge
                :variant="nodeData.item.status === 'conflict' ? 'destructive' : 'secondary'"
              >
                {{ nodeData.item.status }}
              </Badge>
            </div>
            <div class="space-y-1">
              <div class="text-xs font-medium text-muted-foreground">写入目标位置</div>
              <div class="break-all rounded-md bg-muted px-3 py-2 font-mono text-[11px]">
                {{ nodeData.item.target || "由客户端全局目录决定" }}
              </div>
            </div>

            <Separator />

            <div class="space-y-2">
              <div class="flex items-center justify-between">
                <div class="text-xs font-medium text-muted-foreground">已绑定配置</div>
                <Badge variant="secondary">{{ agentBoundConfigs.length }}</Badge>
              </div>
              <div
                v-for="cfg in agentBoundConfigs"
                :key="cfg.name"
                class="flex items-center justify-between gap-2 rounded-md border border-border px-3 py-2"
              >
                <div class="min-w-0">
                  <div class="truncate text-sm">{{ cfg.name }}</div>
                  <div class="truncate text-[11px] text-muted-foreground">
                    {{ cfg.package }}
                    {{ cfg.enabled ? "" : " · 已停用" }}
                  </div>
                </div>
                <Button
                  size="xs"
                  variant="outline"
                  @click="unbindConfig(nodeData.item.id.replace('agent:', ''), cfg.name)"
                >
                  <Unplug class="size-3" /> 解绑
                </Button>
              </div>
              <div
                v-if="agentBoundConfigs.length === 0"
                class="rounded-md border border-dashed border-border px-3 py-4 text-center text-xs text-muted-foreground"
              >
                尚未绑定配置
              </div>
            </div>

            <div v-if="agentBindableConfigs.length > 0" class="space-y-2">
              <div class="text-xs font-medium text-muted-foreground">绑定配置</div>
              <div
                v-for="cfg in agentBindableConfigs"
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
                  <Link2 class="size-3" /> 绑定
                </Button>
              </div>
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
            <SheetTitle class="text-base">连线</SheetTitle>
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
                  ? "配置使用该包"
                  : "配置应用到 Agent"
              }}
            </span>
          </div>
          <Button
            v-if="selectedEdgeInfo.kind === 'apply'"
            variant="destructive"
            size="sm"
            @click="removeApplyEdge"
          >
            <Unplug class="size-3.5" /> 解除绑定
          </Button>
        </div>
      </template>
    </SheetContent>
  </Sheet>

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
          取消
        </Button>
        <Button
          type="button"
          variant="destructive"
          size="sm"
          :disabled="deleting"
          @click="confirmDeletion"
        >
          {{ deleting ? "删除中…" : (confirmDelete?.label ?? "删除") }}
        </Button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>
