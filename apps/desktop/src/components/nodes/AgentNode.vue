<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@xyflow/vue";
import { cn } from "@/lib/utils";
import type { AgentNode } from "@/api";
import { agentDisplayLabel, t } from "@/lib/i18n";
import AgentLogo from "@/components/AgentLogo.vue";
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
      return "bg-green-500";
    case "missing":
    case "drifted":
      return "bg-amber-500";
    case "conflict":
      return "bg-destructive";
    case "empty":
      return item.value.configs.length === 0 ? "bg-muted-foreground/40" : "bg-chart-2";
    default:
      return "bg-muted-foreground/40";
  }
});

const statusLabel = computed(() => {
  switch (item.value.status) {
    case "ok":
      return t("status.ok");
    case "missing":
      return t("status.missing");
    case "drifted":
      return t("status.drifted");
    case "conflict":
      return t("status.conflict");
    case "empty":
      return item.value.configs.length === 0 ? t("status.unbound") : t("status.empty");
    default:
      return item.value.status;
  }
});
</script>

<template>
  <div
    class="icydog-node w-[224px] rounded-lg border border-border bg-card px-3 py-2.5 text-card-foreground shadow-sm"
    :class="
      cn(
        active && 'is-action-active',
        selected && 'ring-2 ring-ring ring-offset-1 ring-offset-background',
      )
    "
  >
    <Handle id="in" type="target" :position="Position.Left" class="!size-2 !border-2 !border-background !bg-muted-foreground" />
    <div class="flex items-start gap-2">
      <div class="flex size-7 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground">
        <AgentLogo :client="item.client" :scope="item.scope" class="size-3.5" />
      </div>
      <div class="min-w-0 flex-1">
        <div class="flex items-center justify-between gap-2">
          <span class="truncate text-sm font-medium">
            {{ item.scope === "global" ? item.clientLabel : agentDisplayLabel(item) }}
          </span>
          <HintTooltip :content="statusLabel">
            <span class="size-2 shrink-0 rounded-full" :class="statusColor" />
          </HintTooltip>
        </div>
        <div
          v-if="item.scope !== 'global'"
          class="mt-0.5 truncate text-[11px] text-muted-foreground"
        >
          {{ item.target || t("scope.project") }}
        </div>
        <div class="mt-1 text-[10px] text-muted-foreground">
          {{ t("node.configsCount", { count: item.configs.length }) }} · {{ statusLabel }}
        </div>
      </div>
    </div>
  </div>
</template>
