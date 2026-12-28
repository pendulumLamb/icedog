<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@xyflow/vue";
import { cn } from "@/lib/utils";
import type { AgentNode } from "@/api";
import { agentDisplayLabel, t } from "@/lib/i18n";
import { agentStatusColor, agentStatusLabel, projectClientsLabel } from "@/lib/agentStatus";
import AgentLogo from "@/components/AgentLogo.vue";
import HintTooltip from "@/components/HintTooltip.vue";

const props = defineProps<{
  data: any;
  selected?: boolean;
  active?: boolean;
}>();

defineOptions({ inheritAttrs: false });

const item = computed(() => props.data.item as AgentNode);

const statusLabel = computed(() => agentStatusLabel(item.value));
const statusHint = computed(() => {
  if (item.value.status === "pending") return t("project.activationHint");
  if (item.value.projectClients?.length) {
    return t("inspector.projectClients", { clients: projectClientsLabel(item.value) });
  }
  return statusLabel.value;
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
          <HintTooltip :content="statusHint">
            <span class="size-2 shrink-0 rounded-full" :class="agentStatusColor(item)" />
          </HintTooltip>
        </div>
        <HintTooltip v-if="item.scope === 'project'" :content="item.target || t('scope.project')">
          <div class="mt-0.5 truncate text-[10px] text-muted-foreground">
            {{ item.projectClients?.length ? projectClientsLabel(item) : item.target || t("scope.project") }}
          </div>
        </HintTooltip>
        <div class="mt-1 text-[10px] text-muted-foreground">
          {{ t("node.configsCount", { count: item.configs.length }) }} · {{ statusLabel }}
        </div>
      </div>
    </div>
  </div>
</template>
