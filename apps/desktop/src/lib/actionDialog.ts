import { computed, ref } from "vue";

// A write cannot be cancelled after IPC starts. Ignore close requests from
// Escape, the backdrop and the footer until the operation has completed.
export function useActionDialog() {
  const visible = ref(false);
  const pending = ref(false);
  const open = computed({
    get: () => visible.value,
    set: (next: boolean) => {
      if (!pending.value) visible.value = next;
    },
  });
  async function submit(write: () => Promise<boolean>) {
    if (!visible.value || pending.value) return;
    pending.value = true;
    try {
      if (await write()) visible.value = false;
    } finally {
      pending.value = false;
    }
  }
  return { open, pending, submit };
}
