import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

const tray = new URLSearchParams(location.search).get("view") === "tray";
mockWindows(tray ? "tray" : "main");
const emptyGraph = { packages: [], configs: [], agents: [], edges: [], diagnostics: [] };
const emptyReport = { changed: [], errors: [] };
mockIPC((cmd) => {
  switch (cmd) {
    case "get_state_dir":
      return ".icydog-dev";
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
      return "icydog-desktop";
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
