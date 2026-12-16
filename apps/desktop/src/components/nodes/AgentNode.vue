<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@xyflow/vue";
import { Bot } from "@lucide/vue";
import { cn } from "@/lib/utils";
import type { AgentNode } from "@/api";
import HintTooltip from "@/components/HintTooltip.vue";

const props = defineProps<{
  data: any;
  selected?: boolean;
  active?: boolean;
}>();

defineOptions({ inheritAttrs: false });

const item = computed(() => props.data.item as AgentNode);

const statusColor = computed(() => {
  switch (item.value.status) {
    case "ok":
      return "bg-chart-2";
    case "missing":
    case "drifted":
      return "bg-amber-500";
    case "conflict":
      return "bg-destructive";
    default:
      return "bg-muted-foreground/40";
  }
});

const statusLabel = computed(() => {
  switch (item.value.status) {
    case "ok":
      return "已同步";
    case "missing":
      return "缺少写入";
    case "drifted":
      return "存在漂移";
    case "conflict":
      return "存在冲突";
    default:
      return "未绑定";
  }
});
</script>

<template>
  <div
    class="icedog-node w-[224px] rounded-lg border border-border bg-card px-3 py-2.5 text-card-foreground shadow-sm"
    :class="
      cn(
        active && 'is-action-active',
        selected && 'ring-2 ring-ring ring-offset-1 ring-offset-background',
      )
    "
  >
    <Handle type="target" :position="Position.Left" class="!size-2 !border-2 !border-background !bg-muted-foreground" />
    <Handle type="source" :position="Position.Right" class="icedog-tail-handle" />
    <div class="flex items-start gap-2">
      <div class="flex size-7 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground">
        <Bot class="size-3.5" />
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center justify-between gap-2">
          <span class="truncate text-sm font-medium">{{ item.label }}</span>
          <HintTooltip :content="statusLabel">
            <span class="size-2 shrink-0 rounded-full" :class="statusColor" />
          </HintTooltip>
        </div>
        <div class="mt-0.5 truncate text-[11px] text-muted-foreground">
          {{ item.scope === "global" ? "全局" : item.target || "项目" }}
        </div>
        <div class="mt-1 text-[10px] text-muted-foreground">
          {{ item.configs.length }} 个配置 · {{ statusLabel }}
        </div>
      </div>
    </div>
  </div>
</template>
