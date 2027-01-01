// Types and calls shared with src-tauri/src/main.rs and core/src/ui.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type TaskCheck = "unchecked" | "accepted" | "unclear" | "confirmed" | "notChecked";
export interface Task { id: string; title: string; active: boolean; done: boolean; check: TaskCheck; createdAt: number; summary: string; sessions: number; lastUsed: number | null; exceptions: Exception[] }
/** A page or application that the user allowed for one task. */
export interface Exception { id: string; host: string; createdAt: number }
export interface Gate { state: "checking" | "needsTask" | "unclear"; minutes: number | null; scheduleId: string | null; endsAt: number | null }
export interface UsageLimit { id: string; kind: "website" | "application"; target: string; minutesPerDay: number; enabled: boolean }
export interface LimitStatus extends UsageLimit { usedSeconds: number; usedUp: boolean; problem: string | null }
export interface Restriction { name: string; source: string; message: string; assessmentId: string | null; browser: string | null }
export interface Session { id: string; startedAt: number; endsAt: number | null; scheduleId: string | null }
export interface Schedule { id: string; name: string; days: number[]; startMinute: number; endMinute: number; enabled: boolean }
export interface Override { id: string; host: string; createdAt: number; expiresAt: number; provisional: boolean }
export interface BlockedPage { assessmentId: string; title: string; host: string; application: boolean; blockedAt: number; resolved: boolean }
export type SiteList = "strict" | "whitelist" | "privacy" | "blockedApps" | "allowedApps";

export interface Settings {
  strictList: string[]; whitelist: string[]; privacyList: string[]; builtinPrivacy: boolean;
  strictOutsideSessions: boolean; pageReadingConsent: boolean; applicationMonitoring: boolean; windowTitles: boolean;
  strictApps: string[]; allowedApps: string[]; aiEnabled: boolean; blockNeutral: boolean;
  assessingDisplay: "indicator" | "overlay" | "none"; excerptChars: number; assessmentTimeoutSeconds: number;
  cacheHours: number; overrideMinutes: number; defaultSessionMinutes: number;
  model: {
    modelPath: string | null; runtimePath: string | null; backend: "auto" | "gpu" | "cpu";
    gpuLayers: number | null; threads: number | null; contextTokens: number; loadTimeoutSeconds: number;
  };
  resources: {
    ramFloorMib: number; vramFloorMib: number; vramMarginMib: number; sustainedSeconds: number;
    cooldownSeconds: number; releaseDelaySeconds: number;
  };
  extraExtensionIds: string[];
}

export type AiPhase = "off" | "noModel" | "noRuntime" | "idle" | "loading" | "ready" | "suspended" | "failed";

export interface Browser {
  id: string; name: string; firefox: boolean; privateName: string; extensionsPage: string;
  state: "connected" | "silent" | "disconnected" | "unsupported"; privateAccess: boolean | null; setupSeconds: number | null;
}
/** A model that Eclipse can download. `fit` is unknown until the hardware was checked. */
export interface CatalogModel {
  key: string; name: string; parameters: string; quantization: string; license: string; megabytes: number;
  correct: number; decisions: number; testedInEclipse: boolean; caution: string | null; recommended: boolean; alternative: boolean;
  fit: "gpu" | "shared" | "cpu" | "no" | null; installed: boolean; selected: boolean; partialBytes: number;
}
export interface Download { key: string; phase: "preparing" | "downloading" | "waiting" | "verifying" | "failed"; received: number; total: number; message: string | null }
export interface Snapshot {
  version: string; platform: string; now: number; onboarded: boolean; notice: string | null; tasks: Task[]; session: Session | null;
  gate: Gate | null; limits: LimitStatus[]; desktopSupported: boolean; titleAccess: boolean; models: CatalogModel[]; download: Download | null; restriction: Restriction | null; applicationCheck: { name: string; text: string } | null;
  schedules: Schedule[]; nextSchedule: number | null; overrides: Override[]; blocked: BlockedPage[]; settings: Settings;
  ai: { phase: AiPhase; message: string | null; model: { name: string; architecture: string; sizeMib: number } | null; backend: string | null; runtime: { estimate: string; reported: string } | null };
  memory: { ramTotalMib: number; ramAvailableMib: number; vramFreeMib: number | null; vramTotalMib: number | null; pressure: "normal" | "warning" | "critical" | null };
  gpus: string[];
  runtimeMemory: { currentMib: number; peakMib: number } | null;
  cachedDecisions: number; browserConnections: number; incognitoAccess: boolean | null; browsers: Browser[]; extensionId: string; runtimeRelease: string;
}

export interface DisputeResult { outcome: "accepted" | "rejected" | "provisional"; message: string; expiresAt: number | null }

export const snapshot = () => invoke<Snapshot>("snapshot");
export const dispatch = (type: string, values: object = {}) => invoke<Snapshot>("dispatch", { action: { type, ...values } });
export const dispute = (id: string, explanation: string) => invoke<DisputeResult>("dispute", { id, explanation });
export const chooseFile = (kind: "model" | "runtime") => invoke<boolean>("choose_file", { kind });
export const openPlace = (place: "modelPage" | "helpPage" | "extensionFolder" | "firefoxFolder" | "dataFolder" | "permissionPage") => invoke<void>("open_place", { place });
export const autostart = (enabled?: boolean) => invoke<boolean>("autostart", { enabled: enabled ?? null });
export const repairConnection = () => invoke<void>("repair_connection");
export const openSettings = () => invoke<void>("open_settings");
export const askForTitleAccess = () => invoke<void>("ask_for_title_access");
export const quit = () => invoke<void>("quit");
export const onChange = (callback: () => void) => listen("state-changed", callback);
