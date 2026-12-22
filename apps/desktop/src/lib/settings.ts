import { ref, watch } from "vue";

export type Locale = "zh" | "en";
export type Theme = "system" | "dark" | "light";

const STORAGE_KEY = "icedog-settings";

function loadStored(): { locale?: Locale; theme?: Theme } {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as { locale?: string; theme?: string };
    return {
      locale: parsed.locale === "en" ? "en" : parsed.locale === "zh" ? "zh" : undefined,
      theme:
        parsed.theme === "system" || parsed.theme === "dark" || parsed.theme === "light"
          ? parsed.theme
          : undefined,
    };
  } catch {
    return {};
  }
}

const stored = loadStored();
export const locale = ref<Locale>(stored.locale ?? "zh");
export const theme = ref<Theme>(stored.theme ?? "system");

export function setLocale(next: Locale) {
  locale.value = next;
}

export function setTheme(next: Theme) {
  theme.value = next;
}

function prefersDark() {
  return typeof window !== "undefined" && window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function applyTheme() {
  const dark = theme.value === "dark" || (theme.value === "system" && prefersDark());
  const root = document.documentElement;
  root.classList.toggle("dark", dark);
  root.classList.toggle("light", !dark);
  root.style.colorScheme = dark ? "dark" : "light";
  root.lang = locale.value === "zh" ? "zh-CN" : "en";
}

let initialized = false;

export function initSettings() {
  if (initialized) return;
  initialized = true;
  applyTheme();
  window
    .matchMedia("(prefers-color-scheme: dark)")
    .addEventListener("change", () => {
      if (theme.value === "system") applyTheme();
    });
  watch([locale, theme], () => {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({ locale: locale.value, theme: theme.value }),
      );
    } catch {
      // ignore storage failures
    }
    applyTheme();
  });
  window.addEventListener("storage", (event) => {
    if (event.key !== STORAGE_KEY) return;
    const next = loadStored();
    if (next.locale) locale.value = next.locale;
    if (next.theme) theme.value = next.theme;
    applyTheme();
  });
}
