<script setup lang="ts">
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from "@/components/ui/tooltip";

withDefaults(
  defineProps<{
    content: string;
    side?: "top" | "right" | "bottom" | "left";
    delay?: number;
  }>(),
  {
    side: "top",
    delay: 250,
  },
);
</script>

<template>
  <TooltipProvider :delay-duration="delay">
    <Tooltip :disable-hoverable-content="true" :ignore-non-keyboard-focus="true">
      <TooltipTrigger as-child>
        <slot />
      </TooltipTrigger>
      <TooltipContent :side="side" :side-offset="6">
        {{ content }}
      </TooltipContent>
    </Tooltip>
  </TooltipProvider>
</template>
