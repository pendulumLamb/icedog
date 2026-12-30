import { invoke } from "@tauri-apps/api/core";

export function checkDesktopUpdate() {
  return invoke<string | null>("check_desktop_update");
}

export function installDesktopUpdate(version: string) {
  return invoke<void>("install_desktop_update", { version });
}

export function desktopPlatform(): Promise<string> {
  return invoke<string>("desktop_platform");
}

export type PackageKind = "skill" | "mcp";

export interface PackageNode {
  id: string;
  name: string;
  kind: PackageKind;
  sourceLabel: string;
  canUpdate?: boolean;
  digest: string;
  commit: string | null;
  skillNames: string[];
  skillDescriptions: Record<string, string>;
  configCount: number;
  referenceCount: number;
}

export interface ConfigNode {
  id: string;
  name: string;
  package: string;
  packageKind: PackageKind;
  enabled: boolean;
  disabledSkills: string[];
  agentCount: number;
}

export interface AgentNode {
  id: string;
  label: string;
  client: string;
  clientLabel: string;
  scope: "global" | "project";
  target: string | null;
  writeTarget: string | null;
  projectClients?: string[];
  configs: string[];
  status: string;
  message: string | null;
}

export interface GraphEdge {
  id: string;
  source: string;
  target: string;
  kind: "select" | "apply";
}

export interface Diagnostic {
  level: string;
  message: string;
}

export interface GraphSnapshot {
  packages: PackageNode[];
  configs: ConfigNode[];
  agents: AgentNode[];
  edges: GraphEdge[];
  diagnostics: Diagnostic[];
  applyErrors?: string[];
}

export interface ApplyReport {
  changed: string[];
  errors: string[];
}

export interface DoctorReport {
  diagnostics: Diagnostic[];
  changed: string[];
  errors: string[];
}

export interface LayoutData {
  nodes?: Record<string, { x: number; y: number }>;
  viewport?: { x: number; y: number; zoom: number };
}

export function trayOpenAgent(nodeId: string): Promise<void> {
  return invoke<void>("tray_open_agent", { nodeId });
}

export function trayShowMain(): Promise<void> {
  return invoke<void>("tray_show_main");
}

export function trayQuit(): Promise<void> {
  return invoke<void>("tray_quit");
}

export function trayClose(): Promise<void> {
  return invoke<void>("tray_close");
}

export function trayResize(height: number): Promise<void> {
  return invoke<void>("tray_resize", { height });
}

export function fetchGraph(): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("get_graph");
}

export function getStateDir(): Promise<string> {
  return invoke<string>("get_state_dir");
}

export interface StateInfo {
  path: string;
  debug?: boolean;
  overridden?: boolean;
}

export async function getStateInfo(): Promise<StateInfo> {
  // Older desktops reject unknown commands, while the demo may return null.
  const info = await invoke<StateInfo | null>("get_state_info").catch(() => null);
  if (typeof info?.path === "string" && info.path) return info;
  return { path: await getStateDir() };
}

export function openStateDir(): Promise<void> {
  return invoke("open_state_dir");
}

export function openStoreDir(): Promise<void> {
  return invoke("open_store_dir");
}

export function openAgentDir(agentId: string): Promise<void> {
  return invoke("open_agent_dir", { agentId });
}

export interface ImportOutcome {
  snapshot: GraphSnapshot;
  alreadyImportedInto: string | null;
  createdConfig: string | null;
  updated: boolean;
}

export function importPackage(payload: {
  source: string;
  name?: string | null;
  path?: string | null;
}): Promise<ImportOutcome> {
  return invoke<ImportOutcome>("import_package", payload);
}

export interface UpdateOutcome {
  snapshot: GraphSnapshot;
  updated: boolean;
}

export function checkPackageUpdate(packageName: string): Promise<UpdateOutcome> {
  return invoke<UpdateOutcome>("check_package_update", { packageName });
}

export function createConfig(name: string, packageName: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("create_config", { name, package: packageName });
}

export function setConfigEnabled(name: string, enabled: boolean): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("set_config_enabled", { name, enabled });
}

export function renameConfig(name: string, newName: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("rename_config", { name, newName });
}

export function setConfigSkillEnabled(
  name: string,
  skill: string,
  enabled: boolean,
): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("set_config_skill_enabled", { name, skill, enabled });
}

export function deleteConfig(name: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("delete_config", { name });
}

export function deletePackage(packageName: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("delete_package", { package: packageName });
}

export function deleteAgent(agentId: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("delete_agent", { agentId });
}

export function bindAgentConfig(agentId: string, config: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("bind_agent_config", { agentId, config });
}

export function unbindAgentConfig(agentId: string, config: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("unbind_agent_config", { agentId, config });
}

export function addProjectAgent(project: string): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("add_project_agent", { project });
}

export function connectConfigToProject(
  config: string,
  project: string,
): Promise<GraphSnapshot> {
  return invoke<GraphSnapshot>("connect_config_to_project", { config, project });
}

export function applyAll(): Promise<ApplyReport> {
  return invoke<ApplyReport>("apply_all");
}

export function runDoctor(fix: boolean): Promise<DoctorReport> {
  return invoke<DoctorReport>("doctor", { fix });
}

export interface RestoreReport {
  snapshot: GraphSnapshot;
  changed: string[];
  errors: string[];
}

export function restoreAll(): Promise<RestoreReport> {
  return invoke<RestoreReport>("restore_all");
}

export function prepareUninstall(): Promise<void> {
  return invoke<void>("prepare_uninstall");
}

export function loadLayout(): Promise<LayoutData> {
  return invoke<LayoutData>("load_layout");
}

export function saveLayout(value: LayoutData): Promise<void> {
  return invoke("save_layout", { value });
}

export function readLogs(maxLines?: number): Promise<string[]> {
  return invoke<string[]>("read_logs", { maxLines: maxLines ?? null });
}

export interface SelfMcpStatus {
  client: string;
  clientLabel: string;
  path: string;
  state: "ok" | "missing" | "conflict" | "error";
  message: string | null;
}

export function selfMcpStatus(): Promise<SelfMcpStatus[]> {
  return invoke<SelfMcpStatus[]>("self_mcp_status");
}

export function registerSelfMcp(client: string): Promise<SelfMcpStatus[]> {
  return invoke<SelfMcpStatus[]>("register_self_mcp", { client });
}

export interface AgentPlugin {
  id: string;
  name: string;
  version: string | null;
  description: string | null;
  enabled: boolean;
  readOnly?: boolean;
}

export interface AgentPlugins {
  supported: boolean;
  plugins: AgentPlugin[];
  partial?: boolean;
  accountIssue?: "isolated" | "cliMissing" | "cliUnsupported" | "loginRequired"
    | "disabled" | "network" | "timeout" | "invalidResponse" | "unavailable";
}

export function getAgentPlugins(agentId: string): Promise<AgentPlugins> {
  return invoke<AgentPlugins>("agent_plugins", { agentId });
}

export function setAgentPluginEnabled(
  agentId: string,
  pluginId: string,
  enabled: boolean,
): Promise<AgentPlugins> {
  return invoke<AgentPlugins>("set_agent_plugin_enabled", { agentId, pluginId, enabled });
}
