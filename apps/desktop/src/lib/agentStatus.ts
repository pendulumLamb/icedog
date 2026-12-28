import type { AgentNode } from "@/api";
import { t } from "@/lib/i18n";

export function agentStatusLabel(agent: AgentNode) {
  switch (agent.status) {
    case "ok":
    case "pending":
    case "missing":
    case "drifted":
    case "conflict":
      return t(`status.${agent.status}`);
    case "empty":
      return agent.configs.length === 0 ? t("status.unbound") : t("status.empty");
    default:
      return agent.status;
  }
}

export function agentStatusColor(agent: AgentNode) {
  switch (agent.status) {
    case "ok":
      return "bg-green-500";
    case "pending":
    case "missing":
    case "drifted":
      return "bg-amber-500";
    case "conflict":
      return "bg-destructive";
    default:
      return "bg-muted-foreground/40";
  }
}

export function projectClientsLabel(agent: AgentNode) {
  if (agent.status === "pending") return t("status.pending");
  if (agent.projectClients?.length) return agent.projectClients.join(" · ");
  return agentStatusLabel(agent);
}
