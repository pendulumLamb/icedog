import { isTauri } from "@tauri-apps/api/core";
import { computed, ref } from "vue";
import { desktopPlatform } from "@/api";

export type DesktopPlatform = "macos" | "windows";

declare global {
  interface Window {
    __ICYDOG_PREVIEW__?: boolean;
  }
}

function isPlatform(value: unknown): value is DesktopPlatform {
  return value === "macos" || value === "windows";
}

function browserPlatform(): DesktopPlatform {
  return /Mac/i.test(navigator.platform || navigator.userAgent) ? "macos" : "windows";
}

export const nativeWindow = isTauri();
export const platform = ref<DesktopPlatform>(browserPlatform());
export const isMac = computed(() => platform.value === "macos");

function selectPlatform(value: DesktopPlatform) {
  platform.value = value;
  document.documentElement.dataset.platform = value;
}

export async function initPlatform() {
  const value = await desktopPlatform().catch(() => null);
  selectPlatform(isPlatform(value) ? value : browserPlatform());
  // Only an explicit browser preview can change platforms after startup.
  // Installed apps never take platform information from the URL.
  if (!nativeWindow && window.__ICYDOG_PREVIEW__ === true) {
    window.addEventListener("icydog:platform", (event) => {
      const next: unknown = (event as CustomEvent).detail;
      if (isPlatform(next)) selectPlatform(next);
    });
  }
}

export function shortcut(key: string) {
  return isMac.value ? `⌘${key}` : `Ctrl+${key}`;
}

// Applies only to authored path examples, never to an actual path from core,
// a remote repository, or a user-supplied string.
export function examplePaths(text: string) {
  if (isMac.value) return text;
  return text
    .replace(/~\/\.hermes\//g, "%LOCALAPPDATA%/hermes/")
    .replace(/~\//g, "%USERPROFILE%/")
    .replace(/\//g, "\\");
}

export function shellArgument(path: string): string {
  // PowerShell escapes a single quote by doubling it. POSIX shells require
  // closing the quoted section, escaping the quote and reopening it.
  const escaped = path.replace(/'/g, isMac.value ? "'\\''" : "''");
  return `'${escaped}'`;
}
