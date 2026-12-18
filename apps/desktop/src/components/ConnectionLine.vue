<script setup lang="ts">
import { computed } from "vue";
import { getBezierPath } from "@xyflow/vue";

const props = defineProps<{
  fromX: number;
  fromY: number;
  fromPosition: string;
  toX: number;
  toY: number;
  toPosition: string;
  pointer: { x: number; y: number };
  connectionStatus?: string | null;
  toHandle?: unknown;
  toNode?: unknown;
}>();

const opposite: Record<string, string> = {
  left: "right",
  right: "left",
  top: "bottom",
  bottom: "top",
};

const path = computed(() => {
  const hasTarget = Boolean(props.toHandle && props.toNode);
  const targetX = hasTarget ? props.toX : props.pointer.x;
  const targetY = hasTarget ? props.toY : props.pointer.y;
  const targetPosition = hasTarget
    ? props.toPosition
    : (opposite[props.fromPosition] ?? "left");
  const [d] = getBezierPath({
    sourceX: props.fromX,
    sourceY: props.fromY,
    sourcePosition: props.fromPosition as any,
    targetX,
    targetY,
    targetPosition: targetPosition as any,
  });
  return d;
});
</script>

<template>
  <svg class="vue-flow__edges vue-flow__connectionline vue-flow__container">
    <g :class="['vue-flow__connection', connectionStatus]">
      <path :d="path" fill="none" class="vue-flow__connection-path" />
    </g>
  </svg>
</template>
