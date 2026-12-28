<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Check, Copy, Link2, LoaderCircle, Scan } from "@lucide/vue";
import { toast } from "vue-sonner";
import { registerSelfMcp, selfMcpStatus, type SelfMcpStatus } from "@/api";
import AgentLogo from "@/components/AgentLogo.vue";
import { Button } from "@/components/ui/button";
import {
  Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";
import { localizeError, t } from "@/lib/i18n";
import { platform } from "@/lib/platform";
import { useGraphStore } from "@/stores/graph";

const open = defineModel<boolean>("open", { required: true });
const store = useGraphStore();
const agents = ref<SelfMcpStatus[]>([]);
const detecting = ref(false);
const binding = ref("");
const error = ref("");
const copied = ref(false);
const ready = computed(() => agents.value.some((agent) => agent.state === "ok"));
const paused = computed(() => store.snapshot?.configs.some(
  (config) => config.package === "icydog" && !config.enabled && config.agentCount > 0,
));
let request = 0;

async function detect() {
  const current = ++request;
  detecting.value = true;
  agents.value = [];
  error.value = "";
  try {
    const statuses = await selfMcpStatus();
    if (current === request) agents.value = statuses;
  } catch (err) {
    if (current === request) error.value = localizeError(err);
  } finally {
    if (current === request) detecting.value = false;
  }
}

watch([open, platform], ([visible]) => {
  copied.value = false;
  if (visible) void detect();
});

async function bind(agent: SelfMcpStatus) {
  if (!store.beginAction()) return;
  binding.value = agent.client;
  error.value = "";
  try {
    agents.value = await registerSelfMcp(agent.client);
    await store.refresh();
    if (agents.value.some((item) => item.client === agent.client && item.state === "ok")) {
      toast.success(t("setup.bound", { name: agent.clientLabel }));
    } else {
      error.value = t("setup.verify");
    }
  } catch (err) {
    const message = localizeError(err);
    await detect();
    await store.refresh();
    error.value = message;
  } finally {
    binding.value = "";
    store.endAction();
  }
}

const promptText = ref<HTMLElement>();
async function copy() {
  try {
    await navigator.clipboard.writeText(t("help.organizePrompt"));
    copied.value = true;
  } catch {
    if (promptText.value) window.getSelection()?.selectAllChildren(promptText.value);
    toast.info(t("settings.mcpCopyFailed"));
  }
}
</script>

<template>
  <Dialog :open="open" @update:open="(value) => { if (!binding) open = value }">
    <DialogContent class="max-h-[90vh] gap-5 overflow-y-auto sm:max-w-[490px]" :show-close-button="!binding">
      <DialogHeader>
        <DialogTitle>{{ t("setup.title") }}</DialogTitle>
        <DialogDescription>{{ t("setup.intro") }}</DialogDescription>
      </DialogHeader>
      <section class="space-y-2">
        <div class="flex items-center justify-between">
          <h3 class="text-sm font-medium">{{ t("setup.first") }}</h3>
          <Button variant="ghost" size="sm" class="h-7 gap-1.5 px-2 text-xs" :disabled="detecting || !!binding" @click="detect">
            <Scan class="size-3.5" /> {{ t("setup.detect") }}
          </Button>
        </div>
        <p v-if="paused" class="text-xs leading-relaxed text-amber-700 dark:text-amber-300">{{ t("setup.paused") }}</p>
        <p v-if="detecting" class="text-sm text-muted-foreground">{{ t("settings.mcpLoading") }}</p>
        <ul v-else-if="agents.length" class="max-h-[32vh] divide-y overflow-y-auto rounded-lg border">
          <li v-for="agent in agents" :key="agent.client" class="flex items-center gap-3 px-3 py-2">
            <AgentLogo :client="agent.client" class="size-5 shrink-0" />
            <div class="min-w-0 flex-1">
              <p class="text-sm font-medium">{{ agent.clientLabel }}</p>
              <p class="select-text truncate text-[11px] text-muted-foreground" :title="agent.path">{{ agent.path }}</p>
              <p v-if="agent.message" class="select-text break-all text-xs text-destructive">{{ localizeError(agent.message) }}</p>
            </div>
            <span v-if="agent.state === 'ok'" class="flex items-center gap-1 text-xs text-emerald-700 dark:text-emerald-400">
              <Check class="size-4" /> {{ t("setup.ready") }}
            </span>
            <Button
              v-else-if="agent.state === 'missing'"
              size="sm" variant="outline" class="h-7 px-2.5 text-xs"
              :aria-label="t('setup.bindName', { name: agent.clientLabel })"
              :disabled="store.busy || store.loading"
              @click="bind(agent)"
            >
              <LoaderCircle v-if="binding === agent.client" class="size-3 animate-spin" />
              <Link2 v-else class="size-3" />
              {{ t(paused ? "setup.resume" : "setup.bind") }}
            </Button>
            <span v-else class="text-xs text-destructive">
              {{ t(agent.state === "conflict" ? "settings.mcpStateConflict" : "settings.mcpStateError") }}
            </span>
          </li>
        </ul>
        <p v-else-if="!error" class="rounded-lg border border-dashed p-4 text-sm leading-relaxed text-muted-foreground">
          {{ t("settings.mcpNoAgents") }}
        </p>
        <p v-if="error" role="alert" class="select-text break-all text-xs text-destructive">{{ error }}</p>
      </section>
      <section class="space-y-2">
        <h3 class="text-sm font-medium">{{ t("setup.second") }}</h3>
        <p class="text-xs leading-relaxed text-muted-foreground">{{ t(ready ? "setup.reload" : "setup.wait") }}</p>
        <div v-if="ready" class="space-y-3">
          <p ref="promptText" class="select-text rounded-lg bg-muted p-3 text-sm leading-relaxed">{{ t("help.organizePrompt") }}</p>
          <Button class="w-full" @click="copy">
            <Check v-if="copied" class="size-4" />
            <Copy v-else class="size-4" />
            {{ t(copied ? "setup.copied" : "setup.copy") }}
          </Button>
        </div>
      </section>
    </DialogContent>
  </Dialog>
</template>
