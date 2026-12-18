<script setup lang="ts">
import { computed } from "vue";
import { Handle, Position } from "@xyflow/vue";
import { Package, Wrench } from "@lucide/vue";
import { cn } from "@/lib/utils";
import type { PackageNode } from "@/api";
import { t } from "@/lib/i18n";
import { Badge } from "@/components/ui/badge";

const props = defineProps<{
  data: any;
  selected?: boolean;
  active?: boolean;
}>();

defineOptions({ inheritAttrs: false });

const item = computed(() => props.data.item as PackageNode);
</script>

<template>
  <div
    class="icedog-node w-[224px] rounded-xl border border-border bg-card text-card-foreground shadow-sm"
    :class="
      cn(
        active && 'is-action-active',
        selected && 'ring-2 ring-ring ring-offset-1 ring-offset-background',
      )
    "
  >
    <div class="flex items-center gap-2.5 px-3.5 pt-3">
      <div class="flex size-8 shrink-0 items-center justify-center rounded-lg border border-border/60 bg-secondary/70 text-secondary-foreground shadow-inner">
        <Package v-if="item.kind === 'skill'" class="size-4" />
        <Wrench v-else class="size-4" />
      </div>
      <span class="min-w-0 flex-1 truncate text-[15px] font-semibold leading-5 tracking-tight">
        {{ item.name }}
      </span>
      <Badge
        variant="outline"
        class="shrink-0 rounded-md border-border/70 bg-muted/30 px-1.5 py-0 text-[10px] font-medium text-muted-foreground"
      >
        {{ item.kind === "skill" ? "skill" : "MCP" }}
      </Badge>
    </div>
    <div class="mt-2.5 grid grid-cols-2 divide-x divide-border/60 border-t border-border/60 px-3.5 pb-2.5 pt-2 text-[11px] leading-4">
      <div class="flex items-baseline justify-between pr-2.5">
        <span class="text-muted-foreground">{{ t("node.configsLabel") }}</span>
        <span class="font-mono font-medium tabular-nums text-foreground">{{ item.configCount }}</span>
      </div>
      <div class="flex items-baseline justify-between pl-2.5">
        <span class="text-muted-foreground">{{ t("node.refsLabel") }}</span>
        <span class="font-mono font-medium tabular-nums text-foreground">{{ item.referenceCount }}</span>
      </div>
    </div>
    <Handle id="out" type="source" :position="Position.Right" class="icedog-tail-handle" />
  </div>
</template>
