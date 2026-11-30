/**
 * IPC channel contract + payload types.
 *
 * Single source of truth for every renderer↔main message. Keeping the names
 * and shapes here (in @shared) means the preload bridge and the React UI can't
 * drift apart. All payloads are plain JSON (serializable).
 */

import type {
  ChatTurn,
  CvAiOutcome,
  CvHighlightOutcome,
  JobSourceConfig,
  LocationFilter,
  ParsedCV,
  ProviderConfig,
  ProviderHealth,
  SearchMode,
  SearchRun,
  UserProfile
} from './types';

/* ------------------------------ channel names ---------------------- */

export const IPC = {
  // CV analysis
  cvParse: 'cv:parse',
  cvAiReview: 'cv:ai-review',
  cvAiHighlight: 'cv:ai-highlight',
  pickFile: 'dialog:pick-file',
  // Project CV (persisted until ejected)
  cvGet: 'cv:get',
  cvSave: 'cv:save',
  cvClear: 'cv:clear',

  // AI providers
  providerList: 'provider:list',
  providerSave: 'provider:save',
  providerRemove: 'provider:remove',
  providerSetActive: 'provider:set-active',
  providerHealth: 'provider:health',
  providerActiveHealth: 'provider:active-health',
  providerProbeModels: 'provider:probe-models',

  // Profile
  profileGet: 'profile:get',
  profileSave: 'profile:save',

  // Job search
  searchRun: 'search:run',
  searchStatus: 'search:status', // main → renderer (progress push)
  searchApprove: 'search:approve', // renderer → main (hybrid approval reply)
  sourceList: 'source:list',
  sourceSave: 'source:save',
  sourceRemove: 'source:remove',

  // Shell
  openExternal: 'shell:open-external',

  // Chatbot
  chatAsk: 'chat:ask',
  chatReset: 'chat:reset'
} as const;

export type IpcChannel = (typeof IPC)[keyof typeof IPC];

/* ------------------------------ payload types ---------------------- */

export interface ParseCvRequest {
  filePath: string;
}

export interface PickFileRequest {
  title?: string;
  filters?: { name: string; extensions: string[] }[];
}

export interface AiReviewCvRequest {
  cv: ParsedCV;
}

/** Advanced detail: AI-highlighted issues anchored in the CV text. */
export interface HighlightCvRequest {
  cv: ParsedCV;
}

export interface ProviderHealthRequest {
  providerId: string;
}

/** Probe an unsaved (draft) provider config and list the models it serves. */
export interface ProbeModelsRequest {
  provider: ProviderConfig;
}

export interface ProfileSaveRequest {
  profile: UserProfile;
}

export interface SaveCvRequest {
  cv: ParsedCV;
}

export interface SourceSaveRequest {
  source: JobSourceConfig;
}

export interface OpenExternalRequest {
  url: string;
}

export interface SearchRunRequest {
  mode: SearchMode;
  query: string;
  /** Raw pasted postings (manual source), parsed in the main process. */
  manualBlob?: string;
  /** Optional CV override; defaults to the persisted project CV. */
  cv?: ParsedCV;
  /** Optional geographic filter (country / region) applied before scoring. */
  location?: LocationFilter;
}

export interface ChatAskRequest {
  message: string;
  context: {
    cvSummary?: string;
    searchStatus?: string;
    userName?: string;
  };
}

/** The typed API surface exposed to the renderer via window.gotowork. */
export interface GoToWorkApi {
  parseCv(req: ParseCvRequest): Promise<ParsedCV>;
  /** AI read of the CV; null when no provider is connected, { ok: false } on failure. */
  aiReviewCv(req: AiReviewCvRequest): Promise<CvAiOutcome | null>;
  /** Advanced detail: issues anchored in the CV text; null when no provider. */
  highlightCv(req: HighlightCvRequest): Promise<CvHighlightOutcome | null>;
  pickFile(req?: PickFileRequest): Promise<string | null>;

  listProviders(): Promise<ProviderConfig[]>;
  saveProvider(p: ProviderConfig): Promise<void>;
  removeProvider(id: string): Promise<void>;
  setActiveProvider(id: string): Promise<void>;
  providerHealth(req: ProviderHealthRequest): Promise<ProviderHealth>;
  /** List the models served by a (possibly unsaved) provider config. */
  probeModels(req: ProbeModelsRequest): Promise<ProviderHealth>;
  /** Health of the active (enabled) provider, or null when none is configured. */
  activeProviderHealth(): Promise<ProviderHealth | null>;

  getProfile(): Promise<UserProfile>;
  saveProfile(req: ProfileSaveRequest): Promise<void>;

  /** The persisted project CV, or null until one is inserted. */
  getCv(): Promise<ParsedCV | null>;
  /** Persist a CV for the whole project (until ejected). */
  saveCv(req: SaveCvRequest): Promise<void>;
  /** Eject the project CV. */
  clearCv(): Promise<void>;

  runSearch(req: SearchRunRequest): Promise<SearchRun>;
  onSearchStatus(cb: (run: SearchRun) => void): () => void;
  respondApproval(runId: string, jobId: string, approved: boolean): Promise<void>;
  listSources(): Promise<JobSourceConfig[]>;
  saveSource(req: SourceSaveRequest): Promise<void>;
  removeSource(id: string): Promise<void>;

  /** Open a URL in the user's default browser. */
  openExternal(req: OpenExternalRequest): Promise<void>;

  chatAsk(req: ChatAskRequest): Promise<string>;
  chatReset(): Promise<void>;
}

/** A single chat turn as it appears in the UI (mirrors shared ChatTurn). */
export type { ChatTurn };
