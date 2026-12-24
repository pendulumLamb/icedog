<script setup lang="ts">
import { computed } from "vue";
import { BotMessageSquare } from "@lucide/vue";
import antigravitySvg from "@/assets/icons/antigravity.svg?raw";
import claudeSvg from "@/assets/icons/claude.svg?raw";
import codexSvg from "@/assets/icons/codex.svg?raw";
import cursorSvg from "@/assets/icons/cursor.svg?raw";
import deepseekSvg from "@/assets/icons/deepseek.svg?raw";
import geminiSvg from "@/assets/icons/gemini.svg?raw";
import grokSvg from "@/assets/icons/grok.svg?raw";
import hermesPng from "@/assets/icons/hermes.png";
import kimiSvg from "@/assets/icons/kimi.svg?raw";
import minimaxSvg from "@/assets/icons/minimax.svg?raw";
import ompSvg from "@/assets/icons/omp.svg?raw";
import opencodeSvg from "@/assets/icons/opencode.svg?raw";
import piSvg from "@/assets/icons/pi.svg?raw";
import projectSvg from "@/assets/icons/project.svg?raw";
import zcodePng from "@/assets/icons/zcode.png";

const props = defineProps<{ client: string; scope?: "global" | "project" }>();

const logos: Record<string, string> = {
  "claude-code": claudeSvg,
  "kimi-code": kimiSvg,
  cursor: cursorSvg,
  codex: codexSvg,
  "gemini-cli": geminiSvg,
  "grok-build": grokSvg,
  opencode: opencodeSvg,
  "minimax-code": minimaxSvg,
  "deepseek-harness": deepseekSvg,
  antigravity: antigravitySvg,
  pi: piSvg,
  "oh-my-pi": ompSvg,
};

const rasterLogos: Record<string, string> = {
  hermes: hermesPng,
  zcode: zcodePng,
};

const logoSvg = computed(() =>
  props.scope === "project" ? projectSvg : (logos[props.client] ?? ""),
);
const logoUrl = computed(() =>
  props.scope === "project" ? "" : (rasterLogos[props.client] ?? ""),
);
</script>

<template>
  <span class="inline-flex shrink-0 items-center justify-center [&_svg]:block [&_svg]:size-full">
    <span v-if="logoSvg" class="contents" v-html="logoSvg" />
    <img v-else-if="logoUrl" :src="logoUrl" class="size-full object-contain" alt="" />
    <BotMessageSquare v-else />
  </span>
</template>
