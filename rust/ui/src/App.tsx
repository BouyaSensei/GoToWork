import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { api, type ApprovalRequest, type ChatTurn, type SearchRunRequest } from './api';
import type { Application, ChatContext, CvAiOutcome, CvHighlightOutcome, JobSourceConfig, JobSourceKind, LocationFilter, MatchScore, ParsedCV, ProviderConfig, ProviderHealth, SearchRun, SearchMode, UserProfile } from './bindings';

const MODE_LABEL: Record<SearchMode, string> = { basic: 'Basique', hybrid: 'Hybride', total: 'Totale' };
const MODE_HINT: Record<SearchMode, string> = {
  basic: 'Scoring seul : rien n’est envoyé automatiquement.',
  hybrid: 'Envoi automatique si score ≥ 50 % et écart ≤ 1 cran ; les cas limites demandent votre validation.',
  total: 'Envoi automatique si score ≥ 65 % et séniorité exacte.'
};
const KIND_LABEL: Record<JobSourceKind, string> = { rss: 'Flux RSS / Atom', json: 'API JSON', 'france-travail': 'France Travail' };
// The application status wording shown in the history panel.
const APP_STATUS_LABEL: Record<string, string> = {
  draft: 'brouillon',
  submitted: 'envoyée',
  interview: 'entretien',
  offer: 'offre reçue',
  rejected: 'refusée',
  withdrawn: 'retirée'
};
// The run status wording is the core's `RunStatus::label_fr`, kept identical here.
const STATUS_LABEL: Record<string, string> = {
  idle: 'prêt',
  searching: 'recherche',
  'awaiting-approval': 'validation demandée',
  applying: 'envoi',
  done: 'terminé',
  error: 'erreur'
};

export default function App() {
  const [cv, setCv] = useState<ParsedCV | null>(null);
  const [ai, setAi] = useState<CvAiOutcome | null>(null);
  const [highlights, setHighlights] = useState<CvHighlightOutcome | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [health, setHealth] = useState<ProviderHealth | null>(null);
  const [sources, setSources] = useState<JobSourceConfig[]>([]);
  const [profile, setProfile] = useState<UserProfile | null>(null);
  const [run, setRun] = useState<SearchRun | null>(null);
  const [approval, setApproval] = useState<ApprovalRequest | null>(null);
  const [applications, setApplications] = useState<Application[]>([]);
  const [chat, setChat] = useState<ChatTurn[]>([]);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [query, setQuery] = useState('');
  const [mode, setMode] = useState<SearchMode>('hybrid');
  const [manualBlob, setManualBlob] = useState('');
  const [location, setLocation] = useState<LocationFilter>({});
  const chatEndRef = useRef<HTMLDivElement>(null);
  const chatInputRef = useRef<HTMLTextAreaElement>(null);
  const [draft, setDraft] = useState('');

  useEffect(() => {
    void api.cvGet().then(setCv);
    void api.providerList().then(setProviders);
    void api.sourceList().then(setSources);
    void api.profileGet().then(setProfile);
    void api.applications().then(setApplications);
    void api.activeProviderHealth().then(setHealth);
    const unStatus = api.onSearchStatus(setRun);
    const unApproval = api.onSearchApproval(setApproval);
    return () => {
      void unStatus.then((f) => f());
      void unApproval.then((f) => f());
    };
  }, []);

  const refreshHealth = useCallback(() => {
    void api.activeProviderHealth().then(setHealth);
  }, []);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.ctrlKey && e.key === ',') { e.preventDefault(); setSettingsOpen((v) => !v); }
      if (e.ctrlKey && e.key === 'k') { e.preventDefault(); chatInputRef.current?.focus(); }
      if (e.ctrlKey && e.key === 'Enter') { e.preventDefault(); void runSearch(); }
      if (e.key === 'Escape') setSettingsOpen(false);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const aiAvailable = health?.reachable === true;

  async function pickCv() {
    const path = await api.pickFile();
    if (!path) return;
    setBusy('Lecture du CV…');
    try {
      const parsed = await api.parseCv(path);
      setCv(parsed);
      await api.cvSave(parsed);
      setBusy(null);
      if (aiAvailable) {
        setBusy('Analyse IA du CV…');
        setAi(await api.aiReviewCv(parsed));
        setHighlights(await api.highlightCv(parsed));
        setBusy(null);
      }
    } catch (e) {
      setBusy(`Échec : ${String(e)}`);
    }
  }

  async function runSearch() {
    if (!cv) { setRun(null); setBusy("Aucun CV enregistré — insérez un CV d'abord."); return; }
    setBusy('Recherche en cours…');
    const req: SearchRunRequest = {
      mode,
      query: query.trim(),
      manualBlob: manualBlob.trim() ? manualBlob : undefined,
      location: {
        country: location.country?.trim() || undefined,
        region: location.region?.trim() || undefined
      }
    };
    try {
      const r = await api.runSearch(req);
      setRun(r);
      setApplications(await api.applications());
    } catch (e) {
      setRun(null);
      setBusy(`Échec : ${String(e)}`);
    }
    setBusy(null);
  }

  async function sendChat(message: string) {
    if (!message.trim()) return;
    setDraft('');
    const turn: ChatTurn = { role: 'user', content: message, ts: Date.now() };
    setChat((c) => [...c, turn]);
    const context: ChatContext = {
      userName: profile?.fullName ?? null,
      cvSummary: cv ? `${cv.title ?? 'Rôle'}, ${cv.seniority} (~${cv.estimatedYearsOfExperience} ans). Skills: ${cv.skills.slice(0, 10).join(', ')}.` : null,
      searchStatus: run ? `mode=${run.mode}, status=${run.status}, applications=${run.appliedJobIds.length}` : 'aucune recherche active'
      // the application count is read from the project store by the app, which
      // owns the state — the interface does not send its own copy
    };
    try {
      const reply = await api.chatAsk(message, context);
      setChat((c) => [...c, { role: 'assistant', content: reply, ts: Date.now() }]);
    } catch (e) {
      setChat((c) => [...c, { role: 'assistant', content: `Échec : ${String(e)}`, ts: Date.now() }]);
    }
    chatEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }

  const jobsById = useMemo(() => {
    const m = new Map<string, { title: string; company: string; url: string; location: string }>();
    for (const j of run?.jobs ?? []) m.set(j.id, { title: j.title, company: j.company, url: j.url, location: j.location });
    return m;
  }, [run]);

  return (
    <div className="shell">
      <header className="topbar">
        <div className="brand">GoToWork</div>
        <div className="topbar-actions">
          <span className={`chip ${health?.reachable ? 'chip-ok' : 'chip-down'}`}>
            {health?.reachable ? `IA : ${health.providerId}` : 'IA non connectée'}
          </span>
          <button className="ghost" onClick={() => setSettingsOpen(true)}>Réglages <kbd>Ctrl+,</kbd></button>
        </div>
      </header>

      {busy && <div className="banner">{busy}</div>}

      <main className="surface">
        {/* 1 — CV */}
        <section className="card" id="cv">
          <h2>1 · CV du projet</h2>
          {cv ? (
            <>
              <div className="cv-head">
                <strong>{cv.title ?? 'Intitulé non détecté'}</strong>
                <span className="tag">{cv.seniority} · ~{cv.estimatedYearsOfExperience} ans</span>
              </div>
              <ul className="contacts">
                {cv.contact.email && <li>{cv.contact.email}</li>}
                {cv.contact.phone && <li>{cv.contact.phone}</li>}
                {cv.contact.location && <li>{cv.contact.location}</li>}
              </ul>
              <div className="skills">{cv.skills.slice(0, 24).map((s) => <span key={s} className="pill">{s}</span>)}</div>
              {ai?.ok ? (
                <div className="ai">
                  <p className="verdict">{ai.report!.verdict}</p>
                  <div className="scoreline">
                    <span>Lisibilité ATS : {ai.report!.atsScore}/100</span>
                    <span>{ai.report!.role} · {ai.report!.seniority}</span>
                  </div>
                  {ai.report!.atsComment && <p className="note">{ai.report!.atsComment}</p>}
                  <div className="cols">
                    <div>
                      <h3>Points forts</h3>
                      <ul>{ai.report!.strengths.map((s) => <li key={s}>{s}</li>)}</ul>
                    </div>
                    <div>
                      <h3>À améliorer</h3>
                      <ul>{ai.report!.weaknesses.map((s) => <li key={s}>{s}</li>)}</ul>
                    </div>
                  </div>
                  <h3>Conseils</h3>
                  <ul>{ai.report!.recommendations.map((r) => <li key={r}>{r}</li>)}</ul>
                </div>
              ) : ai && !ai.ok ? (
                <p className="fail">{ai.error}</p>
              ) : null}
              {highlights?.ok && highlights.highlights && highlights.highlights.length > 0 && (
                <div className="highlights">
                  <h3>Détail avancé</h3>
                  <ul>
                    {highlights.highlights.map((h, i) => (
                      <li key={i} className={h.severity === 'critical' ? 'sev-critical' : 'sev-improvement'}>
                        <span>{h.note}</span>
                      </li>
                    ))}
                  </ul>
                </div>
              )}
              <div className="actions">
                <button onClick={pickCv}>Choisir un fichier…</button>
                {aiAvailable && (
                  <button
                    onClick={async () => {
                      setBusy('Analyse IA du CV…');
                      setAi(await api.aiReviewCv(cv));
                      setHighlights(await api.highlightCv(cv));
                      setBusy(null);
                    }}
                  >
                    Relire avec l’IA
                  </button>
                )}
                <button
                  className="danger"
                  onClick={async () => {
                    await api.cvClear();
                    setCv(null);
                    setAi(null);
                    setHighlights(null);
                  }}
                >
                  Retirer le CV
                </button>
              </div>
            </>
          ) : (
            <>
              <p className="muted">Aucun CV enregistré. Le CV reste dans le projet jusqu’à son retrait.</p>
              <button onClick={pickCv}>Choisir un fichier (.pdf, .docx, .txt, .md)…</button>
            </>
          )}
        </section>

        {/* 2 — Search */}
        <section className="card search" id="search">
          <h2>2 · Recherche et candidatures</h2>
          <label className="field">
            <span>Requête</span>
            <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder="react paris" autoFocus />
          </label>
          <div className="row2">
            <label className="field">
              <span>Mode</span>
              <select value={mode} onChange={(e) => setMode(e.target.value as SearchMode)}>
                {(['basic', 'hybrid', 'total'] as SearchMode[]).map((m) => (
                  <option key={m} value={m}>{MODE_LABEL[m]}</option>
                ))}
              </select>
            </label>
            <label className="field">
              <span>Pays</span>
              <input value={location.country ?? ''} onChange={(e) => setLocation({ ...location, country: e.target.value })} placeholder="France" />
            </label>
            <label className="field">
              <span>Région / ville</span>
              <input value={location.region ?? ''} onChange={(e) => setLocation({ ...location, region: e.target.value })} placeholder="Paris" />
            </label>
          </div>
          <p className="hint">{MODE_HINT[mode]}</p>
          <details className="paste">
            <summary>Coller des offres (source manuelle)</summary>
            <textarea
              value={manualBlob}
              onChange={(e) => setManualBlob(e.target.value)}
              placeholder="Intitulé | Société | url — description"
              rows={6}
            />
          </details>
          <button className="primary" onClick={runSearch}>
            Lancer la recherche <kbd>Ctrl+Entrée</kbd>
          </button>

          {approval && (
            <div className="gate">
              <strong>Validation demandée</strong>
              <p>{approval.title} · {approval.company}</p>
              <div className="actions">
                <button
                  className="primary"
                  onClick={async () => {
                    await api.searchApprove(approval.runId, approval.jobId, true);
                    setApproval(null);
                  }}
                >
                  Envoyer
                </button>
                <button
                  onClick={async () => {
                    await api.searchApprove(approval.runId, approval.jobId, false);
                    setApproval(null);
                  }}
                >
                  Ignorer
                </button>
              </div>
            </div>
          )}

          {run && (
            <>
              <div className="status">
                <span>statut : {STATUS_LABEL[run.status] ?? run.status}</span>
                <span>{run.results.length} offre(s) analysée(s)</span>
                <span>{run.appliedJobIds.length} envoi(s)</span>
              </div>
              <ol className="results">
                {run.results.map((score: MatchScore) => {
                  const job = jobsById.get(score.jobId);
                  return (
                    <li key={score.jobId} className={score.eligibleForAutoApply ? 'ok' : 'no'}>
                      <div className="res-head">
                        <strong>{job?.title ?? score.jobId}</strong>
                        <span className="score">{Math.round(score.score * 100)} %</span>
                        <span className="fit">profil {score.seniorityFit}</span>
                      </div>
                      <div className="res-sub">{job?.company} · {job?.location}</div>
                      <p className="reasons">{score.reasons.join(' ')}</p>
                      {job?.url && job.url !== '#' && (
                        <button className="link" onClick={() => api.openExternal(job.url)}>Ouvrir l’offre</button>
                      )}
                    </li>
                  );
                })}
              </ol>
              <details className="journal">
                <summary>Journal de la course</summary>
                <ul>
                  {run.log.map((l, i) => (
                    <li key={i} className={`lvl-${l.level}`}>{l.message}</li>
                  ))}
                </ul>
              </details>
            </>
          )}
        </section>

        {/* 3 — Sources, applications, copilot */}
        <section className="card" id="sources">
          <h2>3 · Sources d’offres</h2>
          <ul className="sources">
            {sources.map((s) => (
              <li key={s.id}>
                <span>{s.label}</span>
                <span className="kind">{KIND_LABEL[s.kind ?? 'rss']}</span>
                <button
                  className="danger"
                  onClick={async () => {
                    await api.sourceRemove(s.id);
                    setSources(await api.sourceList());
                  }}
                >
                  Retirer
                </button>
              </li>
            ))}
          </ul>
          <AddSource onSaved={async () => setSources(await api.sourceList())} />
        </section>

        <section className="card" id="applications">
          <h2>4 · Candidatures</h2>
          {applications.length === 0 ? (
            <p className="muted">Aucune candidature enregistrée.</p>
          ) : (
            <ul className="apps">
              {applications.map((a) => (
                <li key={a.id}>
                  <strong>{a.jobTitle}</strong>
                  <span>{a.company}</span>
                  <span className={`state state-${a.status}`}>{APP_STATUS_LABEL[a.status] ?? a.status}</span>
                  {a.url && <button className="link" onClick={() => api.openExternal(a.url)}>Voir</button>}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="card chat" id="chat">
          <h2>Copilote <kbd>Ctrl+K</kbd></h2>
          <div className="messages">
            {chat.map((t, i) => (
              <div key={i} className={t.role}>{t.content}</div>
            ))}
            <div ref={chatEndRef} />
          </div>
          <textarea
            ref={chatInputRef}
            rows={3}
            value={draft}
            placeholder="Posez une question sur votre recherche"
            onChange={(e) => setDraft(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey) {
                e.preventDefault();
                void sendChat(draft);
              }
            }}
          />
          <div className="actions">
            <button
              className="primary"
              disabled={!draft.trim()}
              onClick={() => void sendChat(draft)}
            >
              Envoyer
            </button>
            <button
              onClick={async () => {
                await api.chatReset();
                setChat([]);
              }}
            >
              Nouvelle conversation
            </button>
          </div>
        </section>
      </main>

      {settingsOpen && (
        <aside className="drawer">
          <h2>Réglages</h2>
          <ProfileForm profile={profile} onSaved={setProfile} />
          <ProviderList providers={providers} onChanged={async () => {
            setProviders(await api.providerList());
            refreshHealth();
          }} />
          <button className="ghost" onClick={() => setSettingsOpen(false)}>Fermer <kbd>Échap</kbd></button>
        </aside>
      )}
    </div>
  );
}

function AddSource({ onSaved }: { onSaved: () => void }) {
  const [label, setLabel] = useState('');
  const [kind, setKind] = useState<JobSourceKind>('rss');
  const [url, setUrl] = useState('');
  const [clientId, setClientId] = useState('');
  const [clientSecret, setClientSecret] = useState('');
  const [error, setError] = useState('');

  async function save() {
    const source: JobSourceConfig = {
      id: `${kind}_${label || url || 'src'}`,
      label: label || (kind === 'france-travail' ? 'France Travail' : url),
      url,
      kind,
      clientId: clientId || undefined,
      clientSecret: clientSecret || undefined
    };
    try {
      await api.sourceSave(source);
      setError('');
      setLabel('');
      setUrl('');
      onSaved();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="add-source">
      <input placeholder="Nom de la source" value={label} onChange={(e) => setLabel(e.target.value)} />
      <select value={kind} onChange={(e) => setKind(e.target.value as JobSourceKind)}>
        {(['rss', 'json', 'france-travail'] as JobSourceKind[]).map((k) => (
          <option key={k} value={k}>{KIND_LABEL[k]}</option>
        ))}
      </select>
      <input placeholder={kind === 'france-travail' ? 'optionnel (endpoints fixes)' : 'https://…'} value={url} onChange={(e) => setUrl(e.target.value)} />
      {kind === 'france-travail' && (
        <>
          <input placeholder="Client ID" value={clientId} onChange={(e) => setClientId(e.target.value)} />
          <input placeholder="Client secret" value={clientSecret} onChange={(e) => setClientSecret(e.target.value)} />
        </>
      )}
      <button className="primary" onClick={save}>Ajouter</button>
      {error && <p className="fail">{error}</p>}
    </div>
  );
}

function ProfileForm({ profile, onSaved }: { profile: UserProfile | null; onSaved: (p: UserProfile) => void }) {
  const [fullName, setFullName] = useState(profile?.fullName ?? '');
  const [email, setEmail] = useState(profile?.email ?? '');
  return (
    <div className="panel">
      <h3>Profil</h3>
      <label className="field">
        <span>Nom</span>
        <input value={fullName} onChange={(e) => setFullName(e.target.value)} />
      </label>
      <label className="field">
        <span>E-mail</span>
        <input value={email} onChange={(e) => setEmail(e.target.value)} />
      </label>
      <button
        className="primary"
        onClick={async () => {
          const p: UserProfile = {
            fullName,
            email,
            phone: profile?.phone ?? '',
            linkedinUrl: profile?.linkedinUrl ?? '',
            portfolioUrl: profile?.portfolioUrl ?? null,
            location: profile?.location ?? null,
            coverLetter: profile?.coverLetter ?? ''
          };
          await api.profileSave(p);
          onSaved(p);
        }}
      >
        Enregistrer
      </button>
    </div>
  );
}

function ProviderList({ providers, onChanged }: { providers: ProviderConfig[]; onChanged: () => void }) {
  const [draft, setDraft] = useState<ProviderConfig>({
    id: `p_${Date.now()}`,
    kind: 'ollama',
    label: 'Ollama local',
    baseUrl: 'http://127.0.0.1:11434/v1',
    apiKey: '',
    model: 'chatml',
    enabled: true
  });
  const [probe, setProbe] = useState<ProviderHealth | null>(null);

  return (
    <div className="panel">
      <h3>Fournisseurs IA</h3>
      <ul className="providers">
        {providers.map((p) => (
          <li key={p.id}>
            <span>{p.label} — {p.model}</span>
            <button
              onClick={async () => {
                await api.providerSetActive(p.id);
                onChanged();
              }}
            >
              Activer
            </button>
            <button
              className="danger"
              onClick={async () => {
                await api.providerRemove(p.id);
                onChanged();
              }}
            >
              Retirer
            </button>
          </li>
        ))}
      </ul>
      <div className="provider-form">
        <input value={draft.label} onChange={(e) => setDraft({ ...draft, label: e.target.value })} placeholder="Nom" />
        <select value={draft.kind} onChange={(e) => setDraft({ ...draft, kind: e.target.value as ProviderConfig['kind'] })}>
          {(['ollama', 'lmstudio', 'openai-compatible'] as ProviderConfig['kind'][]).map((k) => (
            <option key={k} value={k}>{k}</option>
          ))}
        </select>
        <input value={draft.baseUrl} onChange={(e) => setDraft({ ...draft, baseUrl: e.target.value })} placeholder="http://127.0.0.1:11434/v1" />
        <input value={draft.model} onChange={(e) => setDraft({ ...draft, model: e.target.value })} placeholder="modèle" />
        <button
          onClick={async () => {
            const h = await api.providerProbeModels(draft);
            setProbe(h);
          }}
        >
          Tester
        </button>
        <button
          className="primary"
          onClick={async () => {
            await api.providerSave(draft);
            await api.providerSetActive(draft.id);
            onChanged();
          }}
        >
          Enregistrer et activer
        </button>
      </div>
      {probe && (
        <p className={probe.reachable ? 'ok' : 'fail'}>
          {probe.reachable ? `Joignable (${probe.latencyMs ?? 0} ms), modèles : ${(probe.models ?? []).slice(0, 8).join(', ')}` : `Hors ligne : ${probe.error}`}
        </p>
      )}
    </div>
  );
}
