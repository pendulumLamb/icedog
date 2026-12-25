<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { AppWindow, ChevronRight, Power } from "@lucide/vue";
import logoUrl from "@/assets/logo.webp";
import AgentLogo from "@/components/AgentLogo.vue";
import {
  fetchGraph,
  trayClose,
  trayOpenAgent,
  trayQuit,
  trayResize,
  trayShowMain,
  type AgentNode,
} from "@/api";
import { agentDisplayLabel, t } from "@/lib/i18n";

const root = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
const shownTick = ref(0);
const agents = ref<AgentNode[]>([]);
let unlisten: (() => void) | null = null;
let observer: ResizeObserver | null = null;

const sections = computed(() => {
  const list: { key: string; label: string; agents: AgentNode[] }[] = [];
  const globals = agents.value.filter((agent) => agent.scope === "global");
  const projects = agents.value.filter((agent) => agent.scope === "project");
  if (globals.length > 0) list.push({ key: "agents", label: t("tray.agents"), agents: globals });
  if (projects.length > 0) {
    list.push({ key: "projects", label: t("tray.projects"), agents: projects });
  }
  return list;
});

function statusColor(agent: AgentNode) {
  switch (agent.status) {
    case "ok":
      return "bg-green-500";
    case "missing":
    case "drifted":
      return "bg-amber-500";
    case "conflict":
      return "bg-destructive";
    case "empty":
      return agent.configs.length === 0 ? "bg-muted-foreground/40" : "bg-green-500";
    default:
      return "bg-muted-foreground/40";
  }
}

function statusLabel(agent: AgentNode) {
  switch (agent.status) {
    case "ok":
      return t("status.ok");
    case "missing":
      return t("status.missing");
    case "drifted":
      return t("status.drifted");
    case "conflict":
      return t("status.conflict");
    case "empty":
      return agent.configs.length === 0 ? t("status.unbound") : t("status.empty");
    default:
      return agent.status;
  }
}

function subtitle(agent: AgentNode) {
  return agent.scope === "project" && agent.target ? agent.target : statusLabel(agent);
}

// 把内容实际高度同步给 Rust 端托盘窗口，让面板刚好包住列表（超过上限才滚动）。
function reportHeight() {
  if (!root.value) return;
  void trayResize(root.value.offsetHeight).catch(() => undefined);
}

async function load() {
  try {
    const snapshot = await fetchGraph();
    agents.value = snapshot.agents;
  } catch {
    // keep the previous list if the backend is unavailable
  }
  await nextTick();
  reportHeight();
}

function playEnter() {
  const el = panel.value;
  if (!el || typeof el.animate !== "function") return;
  el.animate(
    [
      { opacity: 0.4, transform: "translateY(4px)" },
      { opacity: 1, transform: "translateY(0)" },
    ],
    { duration: 140, easing: "ease-out", fill: "backwards" },
  );
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") void trayClose().catch(() => undefined);
}

onMounted(async () => {
  window.addEventListener("keydown", onKeydown);
  observer = new ResizeObserver(reportHeight);
  if (root.value) observer.observe(root.value);
  unlisten = await listen("tray-shown", () => {
    shownTick.value += 1;
    void load();
  });
  await load();
  playEnter();
});

watch(shownTick, async () => {
  await nextTick();
  playEnter();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  observer?.disconnect();
  unlisten?.();
});
</script>

<template>
  <div
    ref="root"
    class="w-[280px] overflow-hidden rounded-[12px] bg-[#ebebed] text-foreground shadow-[inset_0_0_0_1px_rgba(0,0,0,0.08),inset_0_1px_0_rgba(255,255,255,0.7)] dark:bg-[#242428] dark:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.08),inset_0_1px_0_rgba(255,255,255,0.1)]"
  >
    <div ref="panel">
      <div class="flex shrink-0 items-center gap-2 px-4 pb-2 pt-3">
        <img :src="logoUrl" alt="" class="size-4 shrink-0 rounded-[3px] object-cover" />
        <span class="text-[15px] font-semibold">icedog</span>
        <span class="ml-auto text-[11px] tabular-nums text-muted-foreground">
          {{ agents.length }}
        </span>
      </div>
      <div class="tray-scroll flex max-h-[600px] flex-col gap-0.5 overflow-y-auto px-1.5 pb-1.5">
        <div
          v-if="agents.length === 0"
          class="px-3 py-4 text-center text-xs text-muted-foreground"
        >
          {{ t("tray.noAgents") }}
        </div>
        <template v-for="(section, index) in sections" :key="section.key">
          <div
            v-if="index > 0"
            class="mx-2 my-1 h-px bg-black/[0.08] dark:bg-white/[0.08]"
          />
          <div class="px-2.5 pb-0.5 pt-1 text-[11px] text-muted-foreground">
            {{ section.label }}
          </div>
          <button
            v-for="agent in section.agents"
            :key="agent.id"
            type="button"
            class="flex w-full items-center gap-2.5 rounded-[10px] px-2.5 py-2 text-left transition-colors hover:bg-black/[0.05] focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring dark:hover:bg-white/[0.08]"
            @click="trayOpenAgent(agent.id)"
          >
            <span
              class="flex size-8 shrink-0 items-center justify-center rounded-lg bg-black/[0.05] dark:bg-white/[0.08]"
            >
              <AgentLogo :client="agent.client" :scope="agent.scope" class="size-[18px]" />
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[13px] font-semibold">
                {{ agentDisplayLabel(agent) }}
              </span>
              <span class="block truncate text-xs text-muted-foreground">
                {{ subtitle(agent) }}
              </span>
            </span>
            <span class="flex shrink-0 items-center gap-1.5">
              <span class="size-1.5 rounded-full" :class="statusColor(agent)" />
              <ChevronRight class="size-4 text-muted-foreground" />
            </span>
          </button>
        </template>
      </div>
      <div
        class="flex shrink-0 items-center gap-1 border-t border-black/[0.08] px-1.5 py-1.5 dark:border-white/[0.08]"
      >
        <button
          type="button"
          class="flex h-8 flex-1 items-center gap-2 rounded-lg px-2.5 text-[13px] text-muted-foreground transition-colors hover:bg-black/[0.05] hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring dark:hover:bg-white/[0.08]"
          @click="trayShowMain()"
        >
          <AppWindow class="size-4" />
          {{ t("tray.showMain") }}
        </button>
        <button
          type="button"
          class="flex h-8 items-center gap-2 rounded-lg px-2.5 text-[13px] text-muted-foreground transition-colors hover:bg-destructive/10 hover:text-destructive focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring dark:hover:bg-destructive/15"
          @click="trayQuit()"
        >
          <Power class="size-4" />
          {{ t("tray.quit") }}
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tray-scroll {
  scrollbar-width: none;
}
.tray-scroll::-webkit-scrollbar {
  display: none;
}
</style>
