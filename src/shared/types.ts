/**
 * Shared domain types for GoToWork.
 * These are the single source of truth consumed by both the Electron main
 * process (backend engines) and the React renderer (UI). Keep them serializable:
 * everything crossing the IPC bridge must be plain JSON.
 */

/* ------------------------------------------------------------------ */
/*  AI providers                                                       */
/* ------------------------------------------------------------------ */

export type ProviderKind = 'ollama' | 'lmstudio' | 'openai-compatible';

export interface ProviderConfig {
  id: string;
  kind: ProviderKind;
  /** Human label shown in the UI, e.g. "Ollama (local)". */
  label: string;
  /** Base URL, e.g. http://127.0.0.1:11434/v1 for Ollama's OpenAI-compat endpoint. */
  baseUrl: string;
  /** Optional API key. Local providers usually leave this empty. */
  apiKey?: string;
  /** Model name, e.g. "qwen2.5-coder:7b" or "local-model". */
  model: string;
  enabled: boolean;
}

export interface ProviderHealth {
  providerId: string;
  reachable: boolean;
  models?: string[];
  error?: string;
  latencyMs?: number;
}

/** A single chat completion request/response, normalized across providers. */
export interface ChatMessage {
  role: 'system' | 'user' | 'assistant';
  content: string;
}

export interface CompletionRequest {
  messages: ChatMessage[];
  temperature?: number;
  maxTokens?: number;
  /** When true the provider must return strict JSON (we parse defensively). */
  jsonMode?: boolean;
}

/* ------------------------------------------------------------------ */
/*  CV analysis                                                        */
/* ------------------------------------------------------------------ */

export interface ContactInfo {
  email?: string;
  phone?: string;
  linkedin?: string;
  location?: string;
  website?: string;
}

/** Structured data extracted from a raw CV document. */
export interface ParsedCV {
  sourceFile: string;
  rawText: string;
  contact: ContactInfo;
  sections: Record<string, string>;
  /** Detected seniority band, inferred from years of experience + keywords. */
  seniority: SeniorityBand;
  estimatedYearsOfExperience: number;
  skills: string[];
  title?: string;
}

export type SeniorityBand = 'junior' | 'mid' | 'senior' | 'lead';

/** A category of key skills as read by the AI (e.g. "Frontend", "IA",
 *  "Intérêts" — interests only when the CV lists them as such). */
export interface CvSkillGroup {
  cat: string;
  items: string[];
}

/** AI-driven read of the CV (recruiter's perspective), produced by the local
 *  provider. Only available when a provider is connected — otherwise the UI
 *  shows nothing for this section. */
export interface CvAiReport {
  /** Overall recruiter assessment, 1–2 sentences. */
  verdict: string;
  /** ATS readability estimate (0-100) from the AI read. */
  atsScore: number;
  /** One-line explanation of the ATS score. */
  atsComment: string;
  /** Role as read by the AI. */
  role: string;
  /** Seniority as read by the AI (short). */
  seniority: string;
  /** Key skills grouped by what they are (tech domain, soft skill, interest…). */
  skillGroups: CvSkillGroup[];
  strengths: string[];
  weaknesses: string[];
  recommendations: string[];
}

/** Result of an AI CV review: a report, a failure reason (provider connected
 *  but the call failed — surfaced in the UI), or null when no provider is
 *  configured/disabled (the UI then shows nothing). */
export type CvAiOutcome =
  | { ok: true; report: CvAiReport }
  | { ok: false; error: string };

/** One highlighted issue in the CV text (advanced detail view). The model
 *  anchors each issue with a verbatim excerpt; the main process resolves it to
 *  exact offsets into `ParsedCV.rawText` (whitespace-tolerant), so the
 *  renderer only slices — never re-matches. */
export interface CvHighlight {
  /** Start offset in rawText (inclusive). */
  start: number;
  /** End offset in rawText (exclusive). */
  end: number;
  /** critical = bloque/dégrade le recrutement (rouge); improvement = axe
   *  d'amélioration facultatif (orange). */
  severity: 'critical' | 'improvement';
  /** Short explanation, shown on hover. */
  note: string;
}

export type CvHighlightOutcome =
  | { ok: true; highlights: CvHighlight[] }
  | { ok: false; error: string };

/* ------------------------------------------------------------------ */
/*  Job search & matching                                              */
/* ------------------------------------------------------------------ */

export interface JobPosting {
  id: string;
  title: string;
  company: string;
  location: string;
  remote: boolean;
  /** Detected seniority requirement from the posting text. */
  requiredSeniority: SeniorityBand;
  salary?: string;
  url: string;
  source: string; // e.g. 'indeed', 'linkedin', 'handwritten'
  description: string;
  postedAt?: string;
}

export interface MatchScore {
  jobId: string;
  /** Overall 0..1 fit between the CV and this posting. */
  score: number;
  seniorityFit: SeniorityBand; // effective band after down/up-weighting
  skillMatches: string[];
  skillGaps: string[];
  reasons: string[];
  /** Whether the mode's guardrails allow auto-applying to this posting. */
  eligibleForAutoApply: boolean;
}

export type SearchMode = 'basic' | 'hybrid' | 'total';

/** Feed format of a job source: classic RSS/Atom XML, a public JSON jobs API,
 *  or the France Travail (Pôle emploi) official API — the only operational
 *  source of French job postings (no public FR RSS feed exists). */
export type JobSourceKind = 'rss' | 'json' | 'france-travail';

/** A configured job source persisted for the whole project. */
export interface JobSourceConfig {
  id: string;
  label: string;
  /** Feed/API URL. Empty for 'france-travail' sources (fixed endpoints). */
  url: string;
  /** Feed format. Absent on sources saved before JSON support → treated as 'rss'. */
  kind?: JobSourceKind;
  /** France Travail OAuth2 client credentials (free account at francetravail.io). */
  clientId?: string;
  clientSecret?: string;
}

/** Geographic filter applied to the fetched postings (case-insensitive substring). */
export interface LocationFilter {
  /** e.g. "France", "Germany", "USA". */
  country?: string;
  /** e.g. "Paris", "Berlin", "Remote". */
  region?: string;
}

export interface SearchRun {
  id: string;
  mode: SearchMode;
  query: string;
  createdAt: number;
  status: 'idle' | 'searching' | 'awaiting-approval' | 'applying' | 'done' | 'error';
  /** The postings found during this run (for display next to the scores). */
  jobs: JobPosting[];
  results: MatchScore[];
  appliedJobIds: string[];
  log: LogEntry[];
  /** The job currently awaiting user approval (hybrid mode), if any. */
  pendingApproval?: { jobId: string; title: string; company: string };
}

export interface LogEntry {
  ts: number;
  level: 'info' | 'warn' | 'error' | 'success';
  message: string;
}

/* ------------------------------------------------------------------ */
/*  Application tracking                                               */
/* ------------------------------------------------------------------ */

export type ApplicationStatus =
  | 'draft'
  | 'submitted'
  | 'interview'
  | 'offer'
  | 'rejected'
  | 'withdrawn';

export interface Application {
  id: string;
  jobId: string;
  jobTitle: string;
  company: string;
  url: string;
  status: ApplicationStatus;
  submittedAt?: number;
  note?: string;
}

/* ------------------------------------------------------------------ */
/*  Profile (the predefined popular fields)                            */
/* ------------------------------------------------------------------ */

export interface UserProfile {
  fullName: string;
  email: string;
  phone: string;
  linkedinUrl: string;
  portfolioUrl?: string;
  location?: string;
  /** Cover letter / motivation letter body, scanned by the AI. */
  coverLetter: string;
}

/* ------------------------------------------------------------------ */
/*  Chatbot                                                            */
/* ------------------------------------------------------------------ */

export interface ChatTurn {
  id: string;
  role: 'user' | 'assistant';
  content: string;
  ts: number;
}
