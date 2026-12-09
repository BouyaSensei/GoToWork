// The API the interface uses: Tauri commands and events, with the same names the
// Electron version used, so the components read the same way.
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { ChatContext, CvAiOutcome, CvHighlightOutcome, JobSourceConfig, LocationFilter, ParsedCV, ProviderConfig, ProviderHealth, ProviderKind, SearchMode, SearchRun, UserProfile, ChatMessage, ApplyFilters } from './bindings';

export interface SearchRunRequest {
  mode: SearchMode;
  query: string;
  manualBlob?: string;
  cv?: ParsedCV;
  location?: LocationFilter;
  filters?: ApplyFilters;
}

export interface ChatTurn {
  role: 'user' | 'assistant';
  content: string;
  ts: number;
}

export interface ApprovalRequest {
  runId: string;
  jobId: string;
  title: string;
  company: string;
  url: string;
}

export const api = {
  parseCv: (filePath: string) => invoke('parse_cv', { filePath }) as Promise<ParsedCV>,
  pickFile: () => invoke('pick_file') as Promise<string | null>,
  pickJsonFile: () => invoke('pick_json_file') as Promise<string | null>,
  pickSavePath: (name: string) => invoke('pick_save_path', { name }) as Promise<string | null>,
  cvGet: () => invoke('cv_get') as Promise<ParsedCV | null>,
  cvSave: (cv: ParsedCV) => invoke('cv_save', { cv }) as Promise<void>,
  cvClear: () => invoke('cv_clear') as Promise<void>,
  aiReviewCv: (cv: ParsedCV) => invoke('cv_ai_review', { cv }) as Promise<CvAiOutcome | null>,
  highlightCv: (cv: ParsedCV) => invoke('cv_ai_highlight', { cv }) as Promise<CvHighlightOutcome | null>,

  providerList: () => invoke('provider_list') as Promise<ProviderConfig[]>,
  providerSave: (provider: ProviderConfig) => invoke('provider_save', { provider }) as Promise<void>,
  providerRemove: (id: string) => invoke('provider_remove', { id }) as Promise<void>,
  providerSetActive: (id: string) => invoke('provider_set_active', { id }) as Promise<void>,
  providerHealth: (providerId: string) => invoke('provider_health', { providerId }) as Promise<ProviderHealth>,
  activeProviderHealth: () => invoke('provider_active_health') as Promise<ProviderHealth | null>,
  providerProbeModels: (provider: ProviderConfig) => invoke('provider_probe_models', { provider }) as Promise<ProviderHealth>,

  profileGet: () => invoke('profile_get') as Promise<UserProfile>,
  profileSave: (profile: UserProfile) => invoke('profile_save', { profile }) as Promise<void>,

  runSearch: (req: SearchRunRequest) => invoke('search_run', { req }) as Promise<SearchRun>,
  searchApprove: (runId: string, jobId: string, approved: boolean) =>
    invoke('search_approve', { runId, jobId, approved }) as Promise<void>,
  onSearchStatus: (cb: (run: SearchRun) => void) => listen('search:status', (e) => cb(e.payload as SearchRun)) as Promise<UnlistenFn>,
  onSearchApproval: (cb: (a: ApprovalRequest) => void) => listen('search:approval', (e) => cb(e.payload as ApprovalRequest)) as Promise<UnlistenFn>,

  sourceList: () => invoke('source_list') as Promise<JobSourceConfig[]>,
  sourceSave: (source: JobSourceConfig) => invoke('source_save', { source }) as Promise<void>,
  historyList: () => invoke('history_list') as Promise<SearchRun[]>,
  /** Ce que l'historique dit de la recherche : compétences manquantes fréquentes
   *  et candidatures envoyées sans réponse depuis le délai. */
  pipeline: () =>
    invoke('pipeline_summary') as Promise<{ gaps: [string, number][]; silent: string[]; followupDays: number }>,

  exportTable: (kind: string, path: string, runId?: string) =>
    invoke('export_table', { kind, path, runId }) as Promise<string>,
  sourceRemove: (id: string) => invoke('source_remove', { id }) as Promise<void>,

  applications: () => invoke('applications_list') as Promise<import('./bindings').Application[]>,
  setApplicationStatus: (id: string, status: import('./bindings').ApplicationStatus) =>
    invoke('application_set_status', { id, status }) as Promise<import('./bindings').Application>,
  openExternal: (url: string) => invoke('open_external', { url }) as Promise<void>,

  chatAsk: (message: string, context: ChatContext) =>
    invoke('chat_ask', { req: { message, context } }) as Promise<string>,
  chatReset: () => invoke('chat_reset') as Promise<void>
};

export type { ChatContext, JobSourceConfig, LocationFilter, ParsedCV, ProviderConfig, ProviderHealth, ProviderKind, SearchMode, SearchRun, UserProfile, ChatMessage };
