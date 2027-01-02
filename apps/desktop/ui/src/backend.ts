// Types and calls shared with src-tauri/src/main.rs and core/src/ui.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type TaskCheck = "unchecked" | "accepted" | "unclear" | "confirmed" | "notChecked" | "unproductive" | "recreational";
export interface Task { id: string; title: string; active: boolean; done: boolean; check: TaskCheck; createdAt: number; summary: string; sessions: number; lastUsed: number | null; exceptions: Exception[] }
/** A page or application that the user allowed for one task. */
export interface Exception { id: string; host: string; createdAt: number }
/** `open`: no schedule, AI is active outside focus sessions. `covered`: the screen is covered until there is a task. */
export interface Gate { state: "checking" | "needsTask" | "unclear"; minutes: number | null; scheduleId: string | null; endsAt: number | null; open: boolean; covered: boolean }
/** The answer to a task from the chatbar. `task` is a rejected one that the user can still keep. */
export interface Verdict { number: number; accepted: boolean; message: string; task: string | null }
export interface UsageLimit { id: string; kind: "website" | "application"; target: string; minutesPerDay: number; enabled: boolean }
export interface LimitStatus extends UsageLimit { usedSeconds: number; usedUp: boolean; problem: string | null }
export interface Restriction { name: string; source: string; message: string; assessmentId: string | null; browser: string | null }
export interface Session { id: string; startedAt: number; endsAt: number | null; scheduleId: string | null; leisure: boolean; /** Set with the schedule, so it stays until the session ends. */ assignedTask: string | null }
export interface Schedule { id: string; name: string; days: number[]; startMinute: number; endMinute: number; enabled: boolean; task: string | null }
export interface Override { id: string; host: string; createdAt: number; expiresAt: number; provisional: boolean; private: boolean }
export interface BlockedPage { assessmentId: string; title: string; host: string; address: string; application: boolean; blockedAt: number; resolved: boolean }
export type SiteList = "strict" | "whitelist" | "privacy" | "blockedApps";

export interface Settings {
  appearance: "system" | "light" | "dark"; alwaysShowChatbar: boolean; sessionIndicator: boolean; notifications: boolean;
  timerWithTask: boolean; checkUpdates: boolean;
  strictList: string[]; alwaysSites: string[]; whitelist: string[]; privacyList: string[];
  strictApps: string[]; alwaysApps: string[]; aiEnabled: boolean; blockNeutral: boolean; evaluateOutsideSessions: boolean; keepModelLoaded: boolean;
  assessingDisplay: "indicator" | "overlay" | "none"; assessmentTimeoutSeconds: number; defaultSessionMinutes: number;
  model: {
    modelPath: string | null; runtimePath: string | null; backend: "auto" | "gpu" | "cpu";
    gpuLayers: number | null; threads: number | null; contextTokens: number; loadTimeoutSeconds: number;
  };
  resources: { cooldownSeconds: number; releaseDelaySeconds: number };
  extraExtensionIds: string[];
}

export type AiPhase = "off" | "noModel" | "noRuntime" | "idle" | "loading" | "ready" | "suspended" | "failed";

export type BrowserState = "connected" | "disconnected" | "notInstalled" | "incomplete" | "unsupported";
export interface Browser {
  id: string; name: string; firefox: boolean; privateName: string; extensionsPage: string; state: BrowserState; privateAccess: boolean | null;
  restricted: boolean; setupSeconds: number | null; passesLeft: number; passesAgain: number | null;
}
/** A model that Eclipse can download. `fit` is unknown until the hardware was checked. */
export interface CatalogModel {
  key: string; name: string; parameters: string; quantization: string; license: string; megabytes: number; ramMib: number; vramMib: number;
  correct: number; decisions: number; testedInEclipse: boolean; caution: string | null; recommended: boolean; alternative: boolean;
  fit: "gpu" | "shared" | "cpu" | "no" | null; installed: boolean; selected: boolean; partialBytes: number;
}
export interface Download { key: string; phase: "preparing" | "downloading" | "waiting" | "verifying" | "failed"; received: number; total: number; message: string | null }
export type SetupStep = "welcome" | "browser" | "permissions" | "model" | "tutorial" | "finish";
export type Lesson = "chatbar" | "task" | "status" | "dispute" | "end" | "schedule";
export interface Setup { finished: boolean; postponed: boolean; step: SetupStep; learned: Lesson[]; testedModel: string | null }
export type ModelTest = { state: "running" | "passed" } | { state: "failed"; message: string };
export interface Snapshot {
  version: string; build: string | null; platform: string; now: number; onboarded: boolean; setup: Setup; modelTest: ModelTest | null; notice: string | null; tasks: Task[]; session: Session | null;
  gate: Gate | null; checkingTask: boolean; canQuit: boolean; verdict: Verdict | null; news: { number: number; text: string } | null; locked: boolean; problem: string | null; limits: LimitStatus[]; desktopSupported: boolean; titleAccess: boolean; models: CatalogModel[]; download: Download | null; restriction: Restriction | null; applicationCheck: { name: string; text: string } | null;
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
/** `null` if the dialog was closed, otherwise the chosen program or an empty text. */
export const chooseFile = (kind: "model" | "runtime" | "application") => invoke<string | null>("choose_file", { kind });
export const openPlace = (place: "modelPage" | "helpPage" | "extensionFolder" | "firefoxFolder" | "dataFolder" | "permissionPage") => invoke<void>("open_place", { place });
export const autostart = (enabled?: boolean) => invoke<boolean>("autostart", { enabled: enabled ?? null });
export const repairConnection = () => invoke<void>("repair_connection");
export const askForTitleAccess = () => invoke<void>("ask_for_title_access");
/** The downloaded file that Eclipse was installed from, if it is known and still there. */
export interface SetupFile { name: string; folder: string; bytes: number | null }
export const setupFile = () => invoke<SetupFile | null>("setup_file");
export const deleteSetupFile = () => invoke<void>("delete_setup_file");
/** Finishes the setup, closes this window and opens the chatbar. */
export const beginUsing = () => invoke<void>("begin_using");
export const quit = () => invoke<void>("quit");
export const installedApps = () => invoke<{ name: string; program: string }[]>("installed_apps");
export const licenses = () => invoke<string>("licenses");

/** Opens the settings at one of their pages. */
export const openSettings = (page = "") => invoke<void>("open_settings", { page });
export const settingsPage = () => invoke<string>("settings_page");

export interface Updates { configured: boolean; phase: "idle" | "checking" | "current" | "available" | "downloading" | "ready" | "failed"; version: string | null; notes: string | null; received: number; total: number; message: string | null }
export const updates = () => invoke<Updates>("updates");
export const checkUpdates = () => invoke<void>("check_updates");
export const downloadUpdate = () => invoke<void>("download_update");
export const installUpdate = () => invoke<void>("install_update");

// ----- Windows without a frame -----

/** The window around the chevron or the chatbar takes the size of its content. */
export const resizeBar = (width: number, height: number, focus: boolean) => invoke<void>("resize_bar", { width, height, focus });
export const resizeSession = (width: number, height: number) => invoke<void>("resize_session", { width, height });
export const dragSession = (grab: [number, number] | null) => invoke<void>("drag_session", { grab });
export interface Message { kind: "loading" | "accepted" | "rejected" | "quit"; text: string }
export const showMessage = (message: Message | null) => invoke<void>("show_message", { message });
export const message = () => invoke<Message | null>("message");

export const onChange = (callback: () => void) => listen("state-changed", callback);
export const onOpenBar = (callback: () => void) => listen("open-bar", callback);
export const onMessage = (callback: () => void) => listen("message-changed", callback);
export const onUpdates = (callback: () => void) => listen("updates-changed", callback);
export const onSettingsPage = (callback: () => void) => listen("settings-page", callback);
