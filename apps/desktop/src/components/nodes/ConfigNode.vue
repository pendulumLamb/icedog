<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@xyflow/vue";
import { SlidersHorizontal } from "@lucide/vue";
import { cn } from "@/lib/utils";
import type { ConfigNode } from "@/api";
import { t } from "@/lib/i18n";
import { useGraphStore } from "@/stores/graph";
import HintTooltip from "@/components/HintTooltip.vue";

const props = defineProps<{
  data: any;
  selected?: boolean;
  active?: boolean;
}>();

defineOptions({ inheritAttrs: false });

const store = useGraphStore();
const item = computed(() => props.data.item as ConfigNode);
const bindingCounts = computed(() => {
  let agents = 0;
  let projects = 0;
  for (const agent of store.snapshot?.agents ?? []) {
    if (!agent.configs.includes(item.value.name)) continue;
    if (agent.scope === "project") projects += 1;
    else agents += 1;
  }
  return { agents, projects };
});
</script>

<template>
  <div
    class="icedog-node w-[236px] rounded-lg border border-border bg-card px-3 py-2.5 text-card-foreground shadow-sm"
    :class="
      cn(
        active && 'is-action-active',
        selected && 'ring-2 ring-ring ring-offset-1 ring-offset-background',
        !item.enabled && 'opacity-60',
      )
    "
  >
    <Handle id="in" type="target" :position="Position.Left" class="!size-2 !border-2 !border-background !bg-muted-foreground" />
    <div class="flex items-start gap-2">
      <div class="flex size-7 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground">
        <SlidersHorizontal class="size-3.5" />
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center justify-between gap-2">
          <span class="truncate text-sm font-medium">{{ item.name }}</span>
          <HintTooltip :content="t(item.enabled ? 'status.enabled' : 'status.disabled')">
            <span
              class="size-2 shrink-0 rounded-full"
              :class="item.enabled ? 'bg-green-500' : 'bg-red-500'"
            />
          </HintTooltip>
        </div>
        <div class="mt-0.5 truncate text-xs text-muted-foreground">
          {{ item.package }}
        </div>
        <div class="mt-1 flex items-center gap-2 text-[10px] text-muted-foreground">
          <span>{{ item.packageKind === "skill" ? "skill" : "MCP" }}</span>
          <span>·</span>
          <span v-if="bindingCounts.agents > 0">
            {{ t("node.agentsCount", { count: bindingCounts.agents }) }}
          </span>
          <span v-if="bindingCounts.agents > 0 && bindingCounts.projects > 0">·</span>
          <span v-if="bindingCounts.projects > 0">
            {{ t("node.projectsCount", { count: bindingCounts.projects }) }}
          </span>
          <span v-if="bindingCounts.agents === 0 && bindingCounts.projects === 0">
            {{ t("node.agentsCount", { count: 0 }) }}
          </span>
          <span v-if="!item.enabled">· {{ t("status.disabled") }}</span>
        </div>
      </div>
    </div>
    <Handle id="out" type="source" :position="Position.Right" class="icedog-tail-handle" />
  </div>
</template>
