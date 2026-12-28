import { mockIPC, mockWindows } from "@tauri-apps/api/mocks";

mockWindows("main");
mockIPC((cmd) => {
  switch (cmd) {
    case "get_state_dir":
      return "C:/Users/venue/.icydog-dev";
    case "load_layout":
      return {};
    case "get_graph":
      return { packages: [], configs: [], agents: [], edges: [], diagnostics: [] };
    case "plugin:window|is_maximized":
      return false;
    default:
      return null;
  }
});

await import("./main");
