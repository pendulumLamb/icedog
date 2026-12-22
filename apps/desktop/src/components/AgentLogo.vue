<script setup lang="ts">
import { computed } from "vue";
import { BotMessageSquare } from "@lucide/vue";
import claudeSvg from "@/assets/icons/claude.svg?raw";
import clineSvg from "@/assets/icons/cline.svg?raw";
import codexSvg from "@/assets/icons/codex.svg?raw";
import cursorSvg from "@/assets/icons/cursor.svg?raw";
import geminiSvg from "@/assets/icons/gemini.svg?raw";
import kimiSvg from "@/assets/icons/kimi.svg?raw";
import projectSvg from "@/assets/icons/project.svg?raw";
import qwenSvg from "@/assets/icons/qwen.svg?raw";
import roocodeSvg from "@/assets/icons/roocode.svg?raw";
import vscodeSvg from "@/assets/icons/vscode.svg?raw";
import windsurfSvg from "@/assets/icons/windsurf.svg?raw";
import zedSvg from "@/assets/icons/zed.svg?raw";

const props = defineProps<{ client: string; scope?: "global" | "project" }>();

const logos: Record<string, string> = {
  "claude-code": claudeSvg,
  "kimi-code": kimiSvg,
  cursor: cursorSvg,
  windsurf: windsurfSvg,
  vscode: vscodeSvg,
  cline: clineSvg,
  "roo-code": roocodeSvg,
  codex: codexSvg,
  "gemini-cli": geminiSvg,
  "qwen-code": qwenSvg,
  zed: zedSvg,
};

const logoSvg = computed(() =>
  props.scope === "project" ? projectSvg : (logos[props.client] ?? ""),
);
</script>

<template>
  <span class="inline-flex shrink-0 items-center justify-center [&_svg]:block [&_svg]:size-full">
    <span v-if="logoSvg" class="contents" v-html="logoSvg" />
    <BotMessageSquare v-else />
  </span>
</template>
