import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

const query = new URLSearchParams(location.search);
const tray = query.get("view") === "tray";
let os = query.get("os");
if (os !== "windows" && os !== "macos") {
  os = /Mac/i.test(navigator.platform || navigator.userAgent) ? "macos" : "windows";
}
window.__ICYDOG_PREVIEW__ = true;
window.addEventListener("icydog:platform", (event) => {
  const next: unknown = (event as CustomEvent).detail;
  if (next === "windows" || next === "macos") os = next;
});
function stateDir() {
  return os === "macos" ? "/Users/you/.icydog-dev" : "C:\\Users\\you\\.icydog-dev";
}
mockWindows(tray ? "tray" : "main");
const emptyGraph = { packages: [], configs: [], agents: [], edges: [], diagnostics: [] };
const emptyReport = { changed: [], errors: [] };
mockIPC((cmd) => {
  switch (cmd) {
    case "desktop_platform":
      return os;
    case "get_state_dir":
      return stateDir();
    case "get_state_info":
      return { path: stateDir(), debug: true, overridden: false };
    case "load_layout":
      return {};
    case "get_graph":
    case "refresh_agents":
      return emptyGraph;
    case "read_logs":
    case "self_mcp_status":
    case "register_self_mcp":
      return [];
    case "self_mcp_command":
      return os === "macos"
        ? "/Applications/icydog.app/Contents/MacOS/icydog-desktop"
        : "C:\\Users\\you\\AppData\\Local\\icydog\\icydog-desktop.exe";
    case "apply_all":
      return emptyReport;
    case "doctor":
      return { ...emptyReport, diagnostics: [] };
    case "restore_all":
      return { ...emptyReport, snapshot: emptyGraph };
    case "import_package":
      throw new Error("Package import requires the desktop app.");
    case "plugin:window|is_maximized":
      return false;
    default:
      return null;
  }
});

await import("./main");
