/**
 * AppService — the main-process orchestrator.
 *
 * Owns the persistent store, the active AI provider, the chatbot, and in-flight
 * search runs. The Electron main entry is a thin IPC router that delegates to
 * this class; keeping all real logic here means it can be unit-tested headless
 * (pass a temp userData dir + injected callbacks) without spinning up Electron.
 */

import { randomUUID } from 'node:crypto';
import type {
  Application,
  CvHighlightOutcome,
  JobPosting,
  JobSourceConfig,
  LocationFilter,
  ParsedCV,
  ProviderConfig,
  ProviderHealth,
  SearchMode,
  SearchRun,
  CvAiOutcome,
  UserProfile
} from '../shared/types';
import { IPC } from '../shared/ipc';
import { Store } from './store';
import { LocalAIProvider, ProviderError } from './ai/provider';
import { Chatbot } from './ai/chatbot';
import { parseCV } from './cv/parser';
import { CV_AI_TIMEOUT_MS, analyzeCvWithAI } from './cv/aiReview';
import { highlightCvWithAI } from './cv/aiHighlight';
import { matchJobs } from './search/matcher';
import { SearchRunManager } from './search/runManager';
import { JobSource, FranceTravailJobSource, JsonApiJobSource, ManualJobSource, RssJobSource } from './search/sources';

export interface AppServiceOptions {
  userDataDir: string;
  /** Called to push a search-run status update to the renderer. */
  onSearchStatus?: (run: SearchRun) => void;
  /** Open a URL in the user's default browser (application link). Injected so
   *  the service stays testable without Electron. */
  openUrl?: (url: string) => Promise<void>;
}

interface PendingApproval {
  resolve: (approved: boolean) => void;
}

export class AppService {
  private readonly store: Store;
  private chatbot: Chatbot | null = null;
  /** runId → jobId → pending approval resolver (hybrid mode). */
  private approvals = new Map<string, Map<string, PendingApproval>>();
  private activeRun: SearchRunManager | null = null;

  constructor(private readonly opts: AppServiceOptions) {
    this.store = new Store(opts.userDataDir);
  }

  async init(): Promise<void> {
    await this.store.init();
  }

  /* ------------------------------ CV analysis ---------------------- */

  async parseCv(filePath: string): Promise<ParsedCV> {
    return parseCV(filePath);
  }

  /* --------------------------- project CV (persisted) ---------------- */

  /** The project CV, kept for the whole project until ejected. */
  getCv(): ParsedCV | null {
    return this.store.get().cv ?? null;
  }

  /** Persist a CV so every view (search matching included) reuses it. */
  async saveCv(cv: ParsedCV): Promise<void> {
    await this.store.update((s) => {
      s.cv = cv;
    });
  }

  /** Eject the project CV. */
  async clearCv(): Promise<void> {
    await this.store.update((s) => {
      s.cv = undefined;
    });
  }

  /** AI read of the CV (recruiter's perspective) via the active provider.
   *  Returns null when no enabled provider is configured (the UI shows
   *  nothing), and { ok: false, error } when the model call fails — so real
   *  failures are surfaced instead of silently swallowed. */
  async aiReviewCv(cv: ParsedCV): Promise<CvAiOutcome | null> {
    const s = this.store.get();
    const cfg = s.providers.find((p) => p.id === s.activeProviderId) ?? s.providers[0];
    if (!cfg || !cfg.enabled) return null;
    try {
      const provider = new LocalAIProvider(cfg, { timeoutMs: CV_AI_TIMEOUT_MS });
      return { ok: true, report: await analyzeCvWithAI(provider, cv) };
    } catch (e) {
      if (e instanceof ProviderError) return { ok: false, error: e.message };
      throw e;
    }
  }

  /** Advanced detail: AI-highlighted issues anchored in the CV text.
   *  Same contract as aiReviewCv — null when no provider is configured. */
  async highlightCv(cv: ParsedCV): Promise<CvHighlightOutcome | null> {
    const s = this.store.get();
    const cfg = s.providers.find((p) => p.id === s.activeProviderId) ?? s.providers[0];
    if (!cfg || !cfg.enabled) return null;
    try {
      const provider = new LocalAIProvider(cfg, { timeoutMs: CV_AI_TIMEOUT_MS });
      return { ok: true, highlights: await highlightCvWithAI(provider, cv) };
    } catch (e) {
      if (e instanceof ProviderError) return { ok: false, error: e.message };
      throw e;
    }
  }

  /* ------------------------------ providers ------------------------ */

  listProviders(): ProviderConfig[] {
    return this.store.get().providers;
  }

  async saveProvider(p: ProviderConfig): Promise<void> {
    await this.store.update((s) => {
      const idx = s.providers.findIndex((x) => x.id === p.id);
      if (idx >= 0) s.providers[idx] = p;
      else s.providers.push(p);
      if (!s.activeProviderId) s.activeProviderId = p.id;
    });
    this.chatbot = null; // invalidate cached chatbot on provider change
  }

  async removeProvider(id: string): Promise<void> {
    await this.store.update((s) => {
      s.providers = s.providers.filter((p) => p.id !== id);
      if (s.activeProviderId === id) s.activeProviderId = s.providers[0]?.id;
    });
    this.chatbot = null;
  }

  async setActiveProvider(id: string): Promise<void> {
    await this.store.update((s) => {
      s.activeProviderId = id;
    });
    this.chatbot = null;
  }

  async providerHealth(providerId: string): Promise<ProviderHealth> {
    const cfg = this.store.get().providers.find((p) => p.id === providerId);
    if (!cfg) throw new ProviderError(`Unknown provider "${providerId}"`, providerId);
    // A disabled provider is reported as down — the UI badge goes red instead
    // of staying green while the endpoint happens to answer.
    if (!cfg.enabled) {
      return { providerId, reachable: false, error: "Provider désactivé" };
    }
    return new LocalAIProvider(cfg).health();
  }

  /** Health of the active provider, or null when none is configured/enabled.
   *  The renderer gates AI-dependent sections on this: no live connection →
   *  those sections return nothing instead of static template content. */
  async activeProviderHealth(): Promise<ProviderHealth | null> {
    const s = this.store.get();
    const cfg = s.providers.find((p) => p.id === s.activeProviderId) ?? s.providers[0];
    if (!cfg || !cfg.enabled) return null;
    return new LocalAIProvider(cfg).health();
  }

  /** Probe an (unsaved) provider config and list the models it serves.
   *  Short timeout: this is a UI probe, not a generation call. */
  async probeModels(cfg: ProviderConfig): Promise<ProviderHealth> {
    return new LocalAIProvider(cfg, { timeoutMs: 10_000 }).health();
  }

  private activeProvider(): LocalAIProvider {
    const s = this.store.get();
    const cfg = s.providers.find((p) => p.id === s.activeProviderId) ?? s.providers[0];
    if (!cfg) throw new ProviderError('No AI provider configured. Add one in Settings.', '');
    return new LocalAIProvider(cfg);
  }

  /* ------------------------------ profile -------------------------- */

  getProfile(): UserProfile {
    return this.store.get().profile;
  }

  async saveProfile(profile: UserProfile): Promise<void> {
    await this.store.update((s) => {
      s.profile = profile;
    });
  }

  /* ------------------------------ search --------------------------- */

  listSources(): JobSourceConfig[] {
    return this.store.get().jobSources;
  }

  async saveSource(source: JobSourceConfig): Promise<void> {
    if (source.kind === 'france-travail' && (!source.clientId?.trim() || !source.clientSecret?.trim())) {
      throw new Error('France Travail : le client ID et le secret sont requis (compte gratuit sur francetravail.io).');
    }
    await this.store.update((s) => {
      const idx = s.jobSources.findIndex((x) => x.id === source.id);
      if (idx >= 0) s.jobSources[idx] = source;
      else s.jobSources.push(source);
    });
  }

  async removeSource(id: string): Promise<void> {
    await this.store.update((s) => {
      s.jobSources = s.jobSources.filter((x) => x.id !== id);
    });
  }

  /** Run a real search for the active mode.
   *
   *  Postings are fetched in the main process from every configured source —
   *  the pasted manual blob plus each saved RSS/Atom feed — then scored
   *  against the project CV (the one persisted on insert, or an explicit
   *  override). The mode decides how far the run goes:
   *    basic  → recommendations only
   *    hybrid → approval gate per eligible job, then apply
   *    total  → auto-apply every eligible job
   */
  async runSearch(req: {
    mode: SearchMode;
    query: string;
    /** Raw pasted postings (manual source). Parsed in the main process. */
    manualBlob?: string;
    /** Optional CV override; defaults to the persisted project CV. */
    cv?: ParsedCV;
    /** Optional geographic filter applied before scoring (so auto-apply in
     *  total mode never targets a job outside the requested area). */
    location?: LocationFilter;
  }): Promise<SearchRun> {
    const cv = req.cv ?? this.store.get().cv;
    if (!cv) throw new Error("Aucun CV enregistré — chargez-en un dans « Analyse CV ».");

    // Holder so the search callback can return the fetched jobs (filled below,
    // before execute() runs it).
    let jobs: JobPosting[] = [];

    const ref: { current: SearchRunManager | null } = { current: null };
    const manager = new SearchRunManager(req.query, req.mode, {
      search: async () => jobs,
      apply: (job) => this.applyToJob(job),
      requestApproval: (job, match) =>
        this.requestApproval(ref.current!.current.id, job, match),
      onStatus: this.opts.onSearchStatus
    });
    ref.current = manager;

    // Build the source list: manual blob + every saved feed (RSS/Atom, JSON API, France Travail).
    const sources: JobSource[] = [];
    if (req.manualBlob && req.manualBlob.trim()) sources.push(new ManualJobSource(req.manualBlob));
    for (const cfg of this.store.get().jobSources) {
      if (cfg.kind === 'france-travail') {
        sources.push(new FranceTravailJobSource(cfg.clientId ?? '', cfg.clientSecret ?? '', cfg.label));
      } else if (cfg.kind === 'json') {
        sources.push(new JsonApiJobSource(cfg.url, cfg.label));
      } else {
        sources.push(new RssJobSource(cfg.url, cfg.label));
      }
    }

    if (sources.length === 0) {
      return manager.fail(
        "Aucune source d'offres : collez des offres ci-dessus ou ajoutez un flux (RSS/API JSON/France Travail)."
      );
    }

    // Fetch every source in parallel; one dead feed must not kill the run.
    const settled = await Promise.allSettled(sources.map((s) => s.search(req.query)));
    const collected: JobPosting[] = [];
    settled.forEach((res, i) => {
      const label = sources[i].label;
      if (res.status === 'fulfilled') {
        collected.push(...res.value);
        manager.addLog('success', `Source « ${label} » : ${res.value.length} offre(s).`);
      } else {
        const msg = res.reason instanceof Error ? res.reason.message : String(res.reason);
        manager.addLog('warn', `Source « ${label} » indisponible : ${msg}`);
      }
    });

    // De-duplicate (same URL, or same title+company when no URL).
    const seen = new Set<string>();
    jobs = collected.filter((j) => {
      const key = (j.url && j.url !== '#' ? j.url : `${j.title}|${j.company}`).toLowerCase();
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });

    // Geographic filter: keep only postings in the requested country/region.
    const loc = req.location;
    if (loc && (loc.country?.trim() || loc.region?.trim())) {
      const before = jobs.length;
      jobs = jobs.filter((j) => matchesLocation(j, loc));
      manager.addLog(
        'info',
        `Filtre géographique (${[loc.country?.trim(), loc.region?.trim()].filter(Boolean).join(', ')}): ${jobs.length}/${before} offre(s) conservée(s).`
      );
    }

    // Score against the CV, then let the mode drive the run.
    manager.setMatches(matchJobs(cv, jobs, { mode: req.mode }));
    this.activeRun = manager;
    return manager.execute();
  }

  /** Hybrid-mode approval gate: resolves when the renderer answers. */
  private requestApproval(runId: string, job: JobPosting, _match: unknown): Promise<boolean> {
    return new Promise<boolean>((resolve) => {
      let perJob = this.approvals.get(runId);
      if (!perJob) {
        perJob = new Map();
        this.approvals.set(runId, perJob);
      }
      perJob.set(job.id, { resolve });
    });
  }

  respondApproval(runId: string, jobId: string, approved: boolean): void {
    const perJob = this.approvals.get(runId);
    const pending = perJob?.get(jobId);
    if (pending && perJob) {
      pending.resolve(approved);
      perJob.delete(jobId);
    }
  }

  /** Record the application and open the posting's application page in the
   *  user's browser — the operational "apply" step without bot-walled site
   *  automation. The record lands in the project history either way. */
  private async applyToJob(job: JobPosting): Promise<Application> {
    const app: Application = {
      id: randomUUID(),
      jobId: job.id,
      jobTitle: job.title,
      company: job.company,
      url: job.url,
      status: 'submitted',
      submittedAt: Date.now()
    };
    await this.store.update((s) => {
      s.applicationHistory.unshift(app);
    });
    if (job.url && /^https?:\/\//i.test(job.url) && this.opts.openUrl) {
      try {
        await this.opts.openUrl(job.url);
      } catch {
        // Opening the browser is best-effort; the application is recorded.
      }
    }
    return app;
  }

  /* ------------------------------ chatbot -------------------------- */

  async chatAsk(message: string, ctx: ChatbotContext): Promise<string> {
    if (!this.chatbot) this.chatbot = new Chatbot(this.activeProvider());
    return this.chatbot.ask(message, ctx);
  }

  chatReset(): void {
    this.chatbot?.reset();
  }

  /** Build the chat context from current state (CV summary + search status). */
  buildChatContext(cv?: ParsedCV): Parameters<Chatbot['ask']>[1] {
    const s = this.store.get();
    return {
      userName: s.profile.fullName || undefined,
      cvSummary: cv
        ? `${cv.title ?? 'Role'}, ${cv.seniority} (~${cv.estimatedYearsOfExperience}y). Skills: ${cv.skills.slice(0, 10).join(', ')}.`
        : undefined,
      searchStatus: this.activeRun
        ? `mode=${this.activeRun.current.mode}, status=${this.activeRun.current.status}, applied=${this.activeRun.current.appliedJobIds.length}`
        : 'no active run'
    };
  }
}

export interface ChatbotContext {
  cvSummary?: string;
  searchStatus?: string;
  userName?: string;
}

/** Case-insensitive geographic match on location, company and description —
 *  postings rarely carry a structured country field, so text matching on the
 *  free-form fields is the pragmatic filter. */
function matchesLocation(job: JobPosting, f: LocationFilter): boolean {
  const hay = `${job.location}\n${job.company}\n${job.description}`.toLowerCase();
  const country = f.country?.trim().toLowerCase();
  const region = f.region?.trim().toLowerCase();
  // The city is the precise key: a posting that names it is inside the area, and
  // feeds rarely write the country next to the city. Without a city, the country
  // name is the only signal available.
  if (region) return hay.includes(region);
  if (country) return hay.includes(country);
  return true;
}

// Re-export for the main entry's IPC wiring.
export { IPC };
