import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
import { api } from './api';
import type {
  Application, ApplicationStatus, ChatContext, ChatMessage, CvAiOutcome, CvHighlight, CvHighlightOutcome,
  JobPosting, JobSourceConfig, MatchScore, ParsedCV, ProviderConfig, ProviderHealth,
  SearchMode, SearchRun, UserProfile,
} from './bindings';

const STATUS_LABEL: Record<string, string> = {
  idle: 'prêt', searching: 'recherche', 'awaiting-approval': 'validation demandée',
  applying: 'envoi', done: 'terminé', error: 'erreur',
};
const SENIORITY_ORDER = ['junior', 'mid', 'senior', 'lead'] as const;
const bandGap = (req: string, cvBand: string) => SENIORITY_ORDER.indexOf(req as never) - SENIORITY_ORDER.indexOf(cvBand as never);

const APP_STATUS_LABEL: Record<string, string> = {
  draft: 'brouillon', submitted: 'envoyée', interview: 'entretien',
  offer: 'offre reçue', rejected: 'refusée', withdrawn: 'retirée',
};
const KIND_LABEL: Record<string, string> = {
  rss: 'flux RSS', json: 'API JSON', 'france-travail': 'France Travail', 'local-file': 'fichier d’offres',
};
const KIND_LONG: Record<string, string> = {
  rss: 'Flux RSS / Atom', json: 'API JSON', 'france-travail': 'France Travail',
  'local-file': 'Fichier d’offres (lecture Scrapling)',
};
const KIND_HINT: Record<string, string> = {
  rss: 'Le flux est relu à chaque recherche. Une URL de flux, en https.',
  json: 'Une API JSON d’offres. Les champs titre, société, lieu, description sont lus.',
  'france-travail': 'L’API officielle de France Travail. Il faut un compte (identifiant et clé).',
  'local-file': 'Le fichier écrit par scripts/scrape_offres.py. Il est relu à chaque recherche, sans réseau.',
};
const MODE_LABEL: Record<string, string> = {
  basic: 'Recommandations seules',
  hybrid: 'Envoi après accord',
  total: 'Envoi automatique',
};
const MODE_HINT: Record<string, string> = {
  basic: 'GoToWork dresse la liste des offres qui vous correspondent. Aucune candidature n’est envoyée.',
  hybrid: 'GoToWork demande votre accord avant d’envoyer une candidature.',
  total: 'GoToWork envoie sans demander, uniquement sur les offres qui correspondent sans écart de séniorité.',
};
const MODE_TECH: Record<string, string> = {
  basic: 'Aucun seuil d’envoi : la liste est produite, le seuil d’auto-envoi n’est pas utilisé.',
  hybrid: 'Envoi proposé à partir d’une correspondance de 50 %, avec au plus un cran d’écart de séniorité.',
  total: 'Envoi automatique à partir de 65 %, sans aucun écart de séniorité.',
};

// une liste longue se lit par morceaux : les premières offres, puis « afficher plus »
const PAGE = 40;

const PRESETS = [
  { label: 'Paris', country: 'France', region: 'Paris' },
  { label: 'Île-de-France', country: 'France', region: 'Île-de-France' },
  { label: 'Lyon', country: 'France', region: 'Lyon' },
  { label: 'Télétravail', country: '', region: 'télétravail' },
  { label: 'Berlin', country: 'Allemagne', region: 'Berlin' },
];

function isUrl(v: string) { return /^https?:\/\//.test(v.trim()); }

/** Le tiroir et la palette gardent le clavier à l'intérieur, puis rendent le focus à l'élément qui les a ouverts. */
function useTrap(ref: RefObject<HTMLElement | null>, active: boolean) {
  useEffect(() => {
    if (!active) return;
    const prev = document.activeElement as HTMLElement | null;
    const node = ref.current;
    const items = () => Array.from(node?.querySelectorAll<HTMLElement>('button, input, select, textarea, [href]') ?? []);
    items()[0]?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== 'Tab') return;
      const list = items();
      if (list.length === 0) return;
      const first = list[0];
      const last = list[list.length - 1];
      if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
      if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    };
    node?.addEventListener('keydown', onKey);
    return () => { node?.removeEventListener('keydown', onKey); prev?.focus(); };
  }, [active, ref]);
}

function Mark({ kind }: { kind: 'cv' | 'source' | 'track' }) {
  // l'absence se dessine dans la même teinte que le reste de l'interface
  const paths = {
    cv: 'M8 3h10l6 6v12H8z M18 9h-6 M11 15l10-8',
    source: 'M6 8h20 M6 14h14 M6 20h8',
    track: 'M7 6h18 M7 12h12 M7 18h6 M21 18l3 3 3-3',
  };
  return (
    <svg viewBox="0 0 28 28" aria-hidden role="presentation">
      <path d={paths[kind]} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" />
    </svg>
  );
}

type Action = { id: string; label: string; hint?: string; run: () => void };

function rich(text: string): ReactNode[] {
  // le copilote écrit en markdown : rendre l'emphase, pas les symboles
  const parts: ReactNode[] = [];
  let i = 0;
  for (const m of text.matchAll(/\*\*(.+?)\*\*/g)) {
    parts.push(<span key={`p${i}`}>{text.slice(i, m.index)}</span>);
    parts.push(<b key={`b${i++}`}>{m[1]}</b>);
    i = (m.index ?? 0) + m[0].length;
  }
  parts.push(<span key="tail">{text.slice(i)}</span>);
  return parts;
}

function SectionHead({ n, title, desc, live }: { n: string; title: string; desc: string; live?: boolean }) {
  // la meme forme pour toutes les sections : un numero, ce que la section fait,
  // et une ligne qui dit ce qu'on y gagne
  return (
    <div className="section-head">
      <p className="eyebrow" aria-live={live ? 'polite' : undefined}><b>{n}</b> · {title}</p>
      <h3>{title}</h3>
      <p>{desc}</p>
    </div>
  );
}

function units(text: string) {
  const out: string[] = [];
  for (let i = 0; i < text.length; i += 1) out.push(text[i]);
  return out;
}

function renderCvText(raw: string, highlights: CvHighlight[]) {
  const chars = units(raw);
  const marks = [...highlights].sort((a, b) => a.start - b.start);
  const parts: { text: string; sev?: string; note?: string }[] = [];
  let cursor = 0;
  for (const m of marks) {
    if (m.start > cursor) parts.push({ text: chars.slice(cursor, m.start).join('') });
    parts.push({ text: chars.slice(m.start, Math.min(m.end, chars.length)).join(''), sev: m.severity, note: m.note });
    cursor = Math.min(m.end, chars.length);
  }
  parts.push({ text: chars.slice(cursor).join('') });
  return parts;
}

export default function App() {
  const [cv, setCv] = useState<ParsedCV | null>(null);
  const [providers, setProviders] = useState<ProviderConfig[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [health, setHealth] = useState<ProviderHealth | null>(null);
  const [profile, setProfile] = useState<UserProfile | null>(null);
  const [sources, setSources] = useState<JobSourceConfig[]>([]);
  const [applications, setApplications] = useState<Application[]>([]);
  const [history, setHistory] = useState<SearchRun[]>([]);
  const [exportMsg, setExportMsg] = useState<string | null>(null);
  const [run, setRun] = useState<SearchRun | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [chat, setChat] = useState<ChatMessage[]>([]);
  const [chatDraft, setChatDraft] = useState('');
  const [ai, setAi] = useState<CvAiOutcome | null>(null);
  const [highlights, setHighlights] = useState<CvHighlight[] | null>(null);

  const [query, setQuery] = useState('');
  const [mode, setMode] = useState<SearchMode>('hybrid');
  const [country, setCountry] = useState('France');
  const [region, setRegion] = useState('Paris');
  const [manualBlob, setManualBlob] = useState('');
  const [sort, setSort] = useState<'score' | 'title' | 'company'>('score');
  const [shown, setShown] = useState(PAGE);

  const [settingsOpen, setSettingsOpen] = useState(false);
  const [theme, setTheme] = useState<string>(() => localStorage.getItem('gtw-theme') ?? 'dark');
  const [copilotOpen, setCopilotOpen] = useState(false);
  const [paletteQuery, setPaletteQuery] = useState('');
  const [paletteIndex, setPaletteIndex] = useState(0);
  const [newSource, setNewSource] = useState({ label: '', url: '', kind: 'rss' as string });
  const [newProvider, setNewProvider] = useState({ label: '', baseUrl: '', model: '', apiKey: '' });
  const [density, setDensity] = useState<string>(() => localStorage.getItem('gtw-density') ?? 'airy');

  const chatInputRef = useRef<HTMLTextAreaElement | null>(null);
  const commandRef = useRef<HTMLInputElement | null>(null);
  const drawerRef = useRef<HTMLElement | null>(null);
  const rowRefs = useRef<(HTMLLIElement | null)[]>([]);

  useTrap(drawerRef, settingsOpen);

  useEffect(() => {
    document.documentElement.dataset.density = density;
    localStorage.setItem('gtw-density', density);
  }, [density]);

  useEffect(() => {
    void (async () => {
      setCv(await api.cvGet());
      setProviders(await api.providerList());
      setProfile(await api.profileGet());
      setSources(await api.sourceList());
      setApplications(await api.applications());
      setHistory(await api.historyList());
      setHealth(await api.activeProviderHealth());
      const active = await api.providerList();
      setActiveId(active.find((p) => p.enabled)?.id ?? null);
    })();
    const offStatus = api.onSearchStatus((r) => {
      rowRefs.current = [];
      setShown(PAGE);
      setRun(r);
      // la campagne terminee est relue depuis le projet : l'historique a l'ecran
      if (r.status === 'done' || r.status === 'error') void api.historyList().then(setHistory);
    });
    const offApproval = api.onSearchApproval((a) => {
      setRun((prev) => (prev ? { ...prev, pendingApproval: { jobId: a.jobId, title: a.title, company: a.company } } : prev));
    });
    return () => { void offStatus; void offApproval; };
  }, []);

  const aiAvailable = providers.length > 0 && health?.reachable === true;
  const cvReady = cv !== null;
  const offersReady = sources.length > 0 || manualBlob.trim().length > 0;
  const searchReady = cvReady && offersReady;

  const jobsById = useMemo(() => {
    const m = new Map<string, JobPosting>();
    for (const j of run?.jobs ?? []) m.set(j.id, j);
    return m;
  }, [run]);

  const ordered = useMemo(() => {
    const list = [...(run?.results ?? [])];
    const name = (id: string, key: 'title' | 'company') => jobsById.get(id)?.[key] ?? '';
    if (sort === 'title') list.sort((a, b) => name(a.jobId, 'title').localeCompare(name(b.jobId, 'title')));
    if (sort === 'company') list.sort((a, b) => name(a.jobId, 'company').localeCompare(name(b.jobId, 'company')));
    if (sort === 'score') list.sort((a, b) => b.score - a.score);
    return list;
  }, [run, sort, jobsById]);

  const visible = ordered.slice(0, shown);
  const rest = ordered.length - visible.length;

  const steps = [
    { id: 'cv', label: 'Choisissez votre CV', done: cvReady, target: 'cv', cta: 'voir mon CV', todo: 'choisir un fichier' },
    { id: 'offers', label: 'Donnez-lui des offres', done: offersReady, hint: 'collez-en, ou ajoutez une source', target: 'sources', cta: 'voir les offres', todo: 'coller des offres' },
    { id: 'search', label: 'Lancez la recherche', done: run !== null, hint: 'il manque ' + (cvReady ? 'des offres' : 'un CV'), target: 'search', cta: 'voir la recherche', todo: 'lancer la recherche' },
    { id: 'ai', label: 'Connectez une IA', done: aiAvailable, hint: 'optionnel', target: 'settings', cta: 'voir les réglages', todo: 'régler l’IA' },
  ];
  const stepsDone = steps.filter((s) => s.done).length;

  const actions: Action[] = [
    { id: 'search', label: 'Lancer la recherche', hint: 'Ctrl+Entrée', run: () => void runSearch() },
    { id: 'cv', label: 'Choisir un fichier de CV', run: () => void pickCv() },
    { id: 'ai', label: 'Relire le CV avec l’IA', run: () => void reviewCv() },
    { id: 'offers', label: 'Ajouter une source d’offres', run: () => focus('sources') },
    { id: 'track', label: 'Aller aux candidatures', run: () => focus('applications') },
    { id: 'history', label: 'Aller à l’historique des recherches', run: () => focus('history') },
    { id: 'export', label: 'Exporter les résultats en tableau CSV', run: () => run && void exportTable('results', `notes-${run.id}.csv`, run.id) },
    { id: 'chat', label: 'Poser une question au copilote', hint: 'Ctrl+K', run: () => { setCopilotOpen(true); focus('chat'); } },
    { id: 'settings', label: 'Ouvrir les réglages', hint: 'Ctrl+,', run: () => setSettingsOpen(true) },
    { id: 'theme', label: `Basculer en thème ${theme === 'light' ? 'sombre' : 'clair'}`, hint: 'Ctrl+Shift+T', run: toggleTheme },
    { id: 'density', label: `Mettre l’interface ${density === 'airy' ? 'resserrée' : 'aérée'}`, run: () => setDensity(density === 'airy' ? 'compact' : 'airy') },
    { id: 'clear', label: 'Retirer le CV du projet', run: async () => { await api.cvClear(); setCv(null); setAi(null); setHighlights(null); } },
  ].filter((a) => {
    if (a.id === 'search') return searchReady;
    if (a.id === 'ai') return cvReady && aiAvailable;
    if (a.id === 'export') return run !== null && run.results.length > 0;
    if (a.id === 'chat') return aiAvailable;
    if (a.id === 'clear') return cvReady;
    return true;
  });

  const filtered = actions.filter((a) => a.label.toLowerCase().includes(paletteQuery.toLowerCase()));

  // la preuve d'une campagne : un tableau CSV écrit où vous le choisissez
  async function exportTable(kind: 'results' | 'history' | 'applications', name: string, runId?: string) {
    const path = await api.pickSavePath(name);
    if (!path) return;
    try {
      const written = await api.exportTable(kind, path, runId);
      setExportMsg(`Tableau écrit : ${written}`);
    } catch (e) {
      setExportMsg(String(e));
    }
  }

  async function pickCv() {
    const path = await api.pickFile();
    if (!path) return;
    setBusy('Lecture du CV…');
    try {
      const parsed = await api.parseCv(path);
      await api.cvSave(parsed);
      setCv(parsed);
      setAi(null);
      setHighlights(null);
    } catch (e) {
      setBusy(String(e));
    }
    setBusy(null);
  }

  async function reviewCv() {
    if (!cv) return;
    setBusy('Analyse IA du CV…');
    const outcome = await api.aiReviewCv(cv);
    setAi(outcome);
    const marks = await api.highlightCv(cv);
    setHighlights(marks?.ok ? (marks.highlights ?? []) : null);
    setBusy(null);
  }

  async function runSearch() {
    if (!cv) {
      setBusy('Aucun CV dans le projet — chargez-le depuis « CV du projet ».');
      return;
    }
    setBusy('Recherche en cours…');
    try {
      const result = await api.runSearch({
        mode, query,
        manualBlob: manualBlob.trim() ? manualBlob : undefined,
        cv,
        location: { country: country.trim() || undefined, region: region.trim() || undefined },
      });
      setRun(result);
      setBusy(null);
    } catch (e) {
      // la cause reste affichée : effacer le message faisait disparaître la raison
      setBusy(String(e));
    }
  }

  async function sendChat(text?: string) {
    const message = (text ?? chatDraft).trim();
    if (!message) return;
    setChat((c) => [...c, { role: 'user', content: message }]);
    setChatDraft('');
    const ctx: ChatContext = {
      userName: profile?.fullName ?? null,
      cvSummary: cv ? `${cv.title ?? ''} · ${cv.seniority} · ${cv.estimatedYearsOfExperience} ans` : null,
      searchStatus: run ? `${STATUS_LABEL[run.status] ?? run.status} · ${run.results.length} résultat(s)` : null,
      applicationCount: applications.length,
    };
    try {
      const answer = await api.chatAsk(message, ctx);
      setChat((c) => [...c, { role: 'assistant', content: answer }]);
    } catch (e) {
      setChat((c) => [...c, { role: 'assistant', content: String(e) }]);
    }
  }

  function focus(target: string) {
    const el = document.getElementById(target);
    el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    if (target === 'chat') chatInputRef.current?.focus();
    if (target === 'search') (document.getElementById('query') as HTMLInputElement | null)?.focus();
    if (target === 'sources') (document.getElementById('source-label') as HTMLInputElement | null)?.focus();
  }

  function toggleTheme() {
    setTheme((t) => (t === 'light' ? 'dark' : 'light'));
  }

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    localStorage.setItem('gtw-theme', theme);
  }, [theme]);

  function runAction(a: Action) {
    a.run();
    setPaletteQuery('');
    setPaletteIndex(0);
    commandRef.current?.blur();
  }

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key === ',') { e.preventDefault(); setSettingsOpen((v) => !v); }
      if ((e.ctrlKey || e.metaKey) && e.key === 'k') { e.preventDefault(); commandRef.current?.focus(); }
      if ((e.ctrlKey || e.metaKey) && e.shiftKey && e.key.toLowerCase() === 't') { e.preventDefault(); toggleTheme(); }
      if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && searchReady) { e.preventDefault(); void runSearch(); }
      if (e.key === 'Escape') { setSettingsOpen(false); setCopilotOpen(false); setPaletteQuery(''); }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  });

  const pending = run?.pendingApproval ?? null;

  return (
    <div className="app">
      <header className="masthead">
        {/* le lien d'evitement est le premier enfant de l'en-tete, dans la langue de la page */}
        <a className="skip-link" href="#top">Aller au travail</a>
        <div className="wrap masthead-inner">
        <div className="wordmark">
          Go<span>To</span>Work
          <p>Recherche d’offres, CV, candidatures</p>
        </div>
        {/* les sections sont atteignables depuis l'en-tete, pas seulement par la commande */}
        <nav className="section-links" aria-label="Sections">
          <a href="#cv">CV</a>
          <a href="#sources">Sources</a>
          <a href="#search">Recherche</a>
          <a href="#applications">Candidatures</a>
          <a href="#history">Historique</a>
        </nav>
        <div className="commandbar">
          <input
            ref={commandRef}
            value={paletteQuery}
            aria-label="Commandes"
            placeholder="Une commande, ou le nom d’une zone…"
            onChange={(e) => { setPaletteQuery(e.target.value); setPaletteIndex(0); }}
            onKeyDown={(e) => {
              if (e.key === 'ArrowDown') { e.preventDefault(); setPaletteIndex((i) => Math.min(i + 1, filtered.length - 1)); }
              if (e.key === 'ArrowUp') { e.preventDefault(); setPaletteIndex((i) => Math.max(i - 1, 0)); }
              if (e.key === 'Enter' && filtered[paletteIndex]) { e.preventDefault(); runAction(filtered[paletteIndex]); }
            }}
          />
          {paletteQuery.length > 0 && (
            <ul className="commandbar-results" role="listbox">
              {filtered.length === 0 && <li className="commandbar-empty">Aucune action avec ce texte.</li>}
              {filtered.map((a, i) => (
                <li
                  key={a.id}
                  role="option"
                  aria-selected={i === paletteIndex}
                  className={i === paletteIndex ? 'active' : ''}
                  onClick={() => runAction(a)}
                >
                  {a.label}
                  {a.hint && <span><kbd>{a.hint}</kbd></span>}
                </li>
              ))}
            </ul>
          )}
        </div>
        <button className="pill" data-state={aiAvailable ? 'ok' : 'fail'} onClick={() => setSettingsOpen(true)}>
          {health?.reachable ? `IA connectée · ${health.models?.[0] ?? providers.find((p) => p.id === activeId)?.model}` : 'IA à régler'}
        </button>
        <button className="ghost" onClick={toggleTheme}>Thème {theme === 'light' ? 'sombre' : 'clair'} <kbd>Ctrl+Shift+T</kbd></button>
        <button className="ghost" onClick={() => setSettingsOpen(true)}>Réglages <kbd>Ctrl+,</kbd></button>
        </div>
      </header>

      <nav className="rail">
        <div className="tracker">
          <div className="tracker-progress" aria-hidden><i style={{ width: `${(stepsDone / steps.length) * 100}%` }} /></div>
          <p>{stepsDone} étape{stepsDone > 1 ? 's' : ''} sur {steps.length} — le copilote vient quand l’IA est réglée.</p>
          <ol>
            {steps.map((s) => (
              <li key={s.id} data-done={s.done ? 'yes' : 'todo'}>
                <b>{s.label}</b>
                <i>{s.done ? '' : s.hint ?? ''}</i>
                <button className="small ghost" onClick={() => focus(s.target)}>{s.done ? s.cta : s.todo}</button>
              </li>
            ))}
          </ol>
        </div>

        <section className="card" id="cv">
          <SectionHead
            n="1"
            title="Votre CV"
            desc="Il sert à noter les offres. Il reste sur votre machine : l’IA ne le voit que si vous demandez une relecture."
          />
          <div className="wrap">
          {cv ? (
            <>
              <p className="identity">{cv.contact.name ?? 'CV sans nom détecté'}</p>
              <p className="identity-sub">{cv.title ?? 'Intitulé non détecté'}</p>
              <div className="chips">
                <span className="chip">{cv.seniority}</span>
                <span className="chip">{cv.estimatedYearsOfExperience} ans estimés</span>
                {cv.contact.location && <span className="chip">{cv.contact.location}</span>}
                {cv.skills.slice(0, 12).map((s) => <span className="chip" key={s}>{s}</span>)}
              </div>
              {highlights && highlights.length > 0 && (
                <p className="cv-text" aria-label="CV avec les points à corriger surlignés">
                  {renderCvText(cv.rawText, highlights).map((p, i) => p.sev
                    ? <mark key={i} data-sev={p.sev} title={p.note}>{p.text}</mark>
                    : <span key={i}>{p.text}</span>)}
                </p>
              )}
              <div className="row-actions">
                <button className="small primary" onClick={() => void reviewCv()} disabled={!aiAvailable}>Relire avec l’IA</button>
                <button className="small ghost" onClick={() => void pickCv()}>Changer de fichier</button>
              </div>
            </>
          ) : (
            <div className="state">
              <Mark kind="cv" />
              <h3>Pas de CV dans ce projet</h3>
              <p>Le CV reste sur votre machine. Il n’est envoyé à l’IA que si vous demandez une relecture.</p>
              <button className="primary" onClick={() => void pickCv()}>Choisir un fichier (.pdf, .docx, .txt, .md)</button>
            </div>
          )}
          </div>
        </section>

        <section className="card" id="sources">
          <SectionHead
            n="2"
            title="D’où viennent les offres"
            desc="Un flux se relit à chaque recherche. Un fichier d’offres écrit par le script de lecture se lit aussi, sans réseau."
          />
          <div className="wrap">
          {sources.length > 0 && (
            <ul className="rowlist">
              {sources.map((s) => (
                <li key={s.id}>
                  {s.label} · {KIND_LABEL[s.kind ?? 'rss'] ?? s.kind}<br />
                  <span className="meta">{s.url}</span>
                  <div className="row-actions">
                    <button className="small danger" onClick={async () => { await api.sourceRemove(s.id); setSources(await api.sourceList()); }}>Retirer</button>
                  </div>
                </li>
              ))}
            </ul>
          )}
          <div className="field" style={{ marginTop: 'var(--s2)' }}>
            <label htmlFor="source-label">Nom de la source</label>
            <input id="source-label" value={newSource.label} onChange={(e) => setNewSource({ ...newSource, label: e.target.value })} placeholder="Flux d’une entreprise" />
          </div>
          <div className="field" style={{ marginTop: 'var(--s2)' }}>
            <label id="source-kind-label">Type de source</label>
            <div className="chips" aria-labelledby="source-kind-label">
              {(['rss', 'json', 'france-travail', 'local-file'] as const).map((k) => (
                <button key={k} className="chip" aria-pressed={newSource.kind === k} aria-label={KIND_LONG[k]}
                  onClick={() => setNewSource({ ...newSource, kind: k })}>{KIND_LABEL[k]}</button>
              ))}
            </div>
            <p className="meta">{KIND_HINT[newSource.kind]}</p>
          </div>
          <div className="field" style={{ marginTop: 'var(--s2)' }}>
            <label htmlFor="source-url">{newSource.kind === 'local-file' ? 'Chemin du fichier' : 'URL'}</label>
            <input id="source-url" value={newSource.url} onChange={(e) => setNewSource({ ...newSource, url: e.target.value })} placeholder={newSource.kind === 'local-file' ? 'D:/tmp/gtw/offres.json' : 'https://…'} />
            {newSource.kind === 'local-file' && (
              <button className="small ghost" onClick={async () => { const p = await api.pickJsonFile(); if (p) setNewSource({ ...newSource, url: p }); }}>Choisir le fichier</button>
            )}
          </div>
          <div className="row-actions">
            <button className="primary small" disabled={!newSource.label.trim() || !newSource.url.trim()} onClick={async () => {
              await api.sourceSave({ id: `src_${Date.now()}`, label: newSource.label, url: newSource.url, kind: newSource.kind as JobSourceConfig['kind'] });
              setSources(await api.sourceList());
              setNewSource({ label: '', url: '', kind: 'rss' });
            }}>Ajouter</button>
          </div>
          {sources.length === 0 && (
            <div className="state">
              <Mark kind="source" />
              <h3>Aucune source d’offres</h3>
              <p>Coller des offres dans la zone de recherche suffit pour une campagne. Une source reste entre les campagnes.</p>
            </div>
          )}
          </div>
        </section>

      </nav>

      <main className="surface" id="top">
        <section className="card" id="search">
          <SectionHead
            n="3"
            title="Rechercher et candidater"
            desc="Le mode dit ce qui est envoyé sans demander. La zone géographique filtre les offres avant la notation."
          />
          <div className="wrap">
          <div className="field">
            <label htmlFor="query">Que cherchez-vous ?</label>
            <input id="query" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="react, node, rust…" />
          </div>
          <div className="grid3" style={{ marginTop: 'var(--s3)' }}>
            <div className="field">
              <label htmlFor="mode">Mode</label>
              <select id="mode" value={mode} onChange={(e) => setMode(e.target.value as SearchMode)}>
                {Object.entries(MODE_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
              </select>
            </div>
            <div className="field">
              <label htmlFor="country">Pays</label>
              <input id="country" value={country} onChange={(e) => setCountry(e.target.value)} style={{ width: 120 }} />
            </div>
            <div className="field">
              <label htmlFor="region">Région / ville</label>
              <input id="region" value={region} onChange={(e) => setRegion(e.target.value)} style={{ width: 120 }} />
            </div>
          </div>
          <div className="chips" aria-label="Zone géographique habituelle">
            {PRESETS.map((p) => (
              <button key={p.label} className="chip" data-on={p.region === region ? 'yes' : 'no'} onClick={() => { setCountry(p.country); setRegion(p.region); }}>{p.label}</button>
            ))}
          </div>
          <p className="meta" style={{ marginTop: 'var(--s2)' }}>{MODE_HINT[mode]}</p>
          <details>
            <summary>Seuils internes de ce mode</summary>
            <p className="meta">{MODE_TECH[mode]}</p>
          </details>

          <details style={{ marginTop: 'var(--s3)' }}>
            <summary>Coller des offres</summary>
            <div className="field" style={{ marginTop: 'var(--s2)' }}>
              <label htmlFor="manual">Une offre par bloc : Intitulé | Société | Lieu | url puis la description. Le lieu sert au filtre géographique.</label>
              <textarea id="manual" rows={6} value={manualBlob} onChange={(e) => setManualBlob(e.target.value)} />
            </div>
          </details>

          <div className="cta">
            <button className="primary" onClick={() => void runSearch()} disabled={!searchReady}>Lancer la recherche</button>
            <kbd>Ctrl+Entrée</kbd>
          </div>

          {busy === 'Recherche en cours…' && (
            <div aria-label="Recherche en cours" aria-live="polite">
              {[0, 1, 2].map((i) => <div key={i} className="skeleton-row"><span className="skeleton" style={{ width: `${55 + i * 15}%` }} /></div>)}
            </div>
          )}

          {!searchReady && (
            <div className="state warn">
              <h3>Il manque {cvReady ? 'des offres' : 'un CV'}</h3>
              <p>{cvReady ? 'Collez des offres, ou ajoutez une source dans la zone 2.' : 'Choisissez votre CV dans la zone 1.'}</p>
            </div>
          )}

          {busy && busy !== 'Recherche en cours…' && (
            <div className="state fail" role="alert">
              <h3>{busy}</h3>
              <p>Vérifiez l’adresse du modèle dans les réglages.</p>
            </div>
          )}

          {pending && (
            <div className="state warn" role="alert">
              <h3>GoToWork veut envoyer : {pending.title} chez {pending.company}</h3>
              <p>Rien n’est envoyé sans votre accord.</p>
              <div className="row-actions">
                <button className="primary" onClick={() => void api.searchApprove(run!.id, pending.jobId, true)}>Envoyer</button>
                <button className="ghost" onClick={() => void api.searchApprove(run!.id, pending.jobId, false)}>Ne pas envoyer</button>
              </div>
            </div>
          )}

          {run && run.log.length > 0 && (
            <details>
              <summary>Journal de la course</summary>
              <ul className="journal">
                {run.log.map((l, i) => <li key={i} data-level={l.level}>{l.message}</li>)}
              </ul>
            </details>
          )}
          </div>
        </section>

        {run && (
          <section className="card" id="results">
            <SectionHead
              n="Résultats"
              title="Offres classées"
              desc={run.results.length === 0 ? 'Aucune offre ne garde la zone et la correspondance demandées.' : 'La note dit la correspondance. ↑ / ↓ lisent la liste, Entrée ouvre l’offre.'}
              live
            />
            <div className="wrap">
            <p className="eyebrow" aria-live="polite" style={{ marginTop: 'calc(-1 * var(--s2))' }}>
              <b>{run.results.length}</b> offre(s) · statut : {STATUS_LABEL[run.status] ?? run.status} · {run.jobs.length} offre(s) sur les sources consultées
            </p>
            {run.results.length === 0 ? (
              <div className="state">
                <h3>Aucune offre ne correspond</h3>
                <p>Élargissez la zone géographique, ou collez d’autres offres. Le filtre géographique garde {run.jobs.length} offre(s) sur les flux consultés.</p>
              </div>
            ) : (
              <>
                <div className="sortbar">
                  <label htmlFor="sort">Trier par</label>
                  <select id="sort" value={sort} onChange={(e) => setSort(e.target.value as typeof sort)}>
                    <option value="score">la note, la plus élevée d’abord</option>
                    <option value="title">l’intitulé de l’offre</option>
                    <option value="company">la société</option>
                  </select>
                </div>
                <ul
                  className="results"
                  role="listbox"
                  aria-label="Offres classées"
                  onKeyDown={(e) => {
                    const rows = rowRefs.current.filter(Boolean) as HTMLLIElement[];
                    const at = rows.indexOf(document.activeElement as HTMLLIElement);
                    if (e.key === 'ArrowDown') { e.preventDefault(); rows[Math.min(at + 1, rows.length - 1)]?.focus(); }
                    if (e.key === 'ArrowUp') { e.preventDefault(); rows[Math.max(at - 1, 0)]?.focus(); }
                    if (e.key === 'Enter' && at >= 0) { e.preventDefault(); const url = rows[at].dataset.url; if (url) void api.openExternal(url); }
                  }}
                >
                  {visible.map((score: MatchScore, i: number) => {
                    const job = jobsById.get(score.jobId);
                    return (
                      <li
                        className="result"
                        key={score.jobId}
                        role="option"
                        aria-selected={i === 0}
                        tabIndex={0}
                        ref={(el) => { rowRefs.current[i] = el; }}
                        data-url={job?.url}
                        aria-label={`${job?.title} chez ${job?.company}, note ${Math.round(score.score * 100)} sur 100`}
                      >
                        <div>
                          <h4>{job?.title}</h4>
                          <p className="meta">{job?.company} · {job?.location} · {job?.source}</p>
                          <p className="explain">{score.reasons.join(' ')}</p>
                          {score.skillGaps.length > 0 && <p className="note">Il manque : {score.skillGaps.slice(0, 5).join(', ')}</p>}
                          {job && bandGap(job.requiredSeniority, cv?.seniority ?? 'mid') !== 0 && (
                            <p className="note">Écart de séniorité : {bandGap(job.requiredSeniority, cv!.seniority)} cran(s).</p>
                          )}
                          <span className="score-bar" aria-hidden><i style={{ width: `${Math.round(score.score * 100)}%` }} /></span>
                        </div>
                        <div>
                          <div className="score" title={`${score.reasons.join(' ')}${score.skillGaps.length ? ' · il manque : ' + score.skillGaps.slice(0, 5).join(', ') : ''}`}>{Math.round(score.score * 100)}<i>/100</i></div>
                          <div className="row-actions">
                            <button className="small ghost" onClick={() => job && void api.openExternal(job.url)}>Voir</button>
                          </div>
                        </div>
                      </li>
                    );
                  })}
                </ul>
                {rest > 0 && (
                  <p className="more">
                    <button onClick={() => setShown(shown + PAGE)}>Afficher {Math.min(rest, PAGE)} offres de plus</button>
                    <span className="meta">{rest} restante(s)</span>
                  </p>
                )}
                <div className="exportbar">
                  <button className="small ghost" onClick={() => void exportTable('results', `notes-${run.id}.csv`, run.id)}>Exporter ce tableau (CSV)</button>
                  <span>une ligne par offre : note, intitulé, société, lien, raison du score</span>
                </div>
              </>
            )}
            </div>
          </section>
        )}

        <section className="card" id="history">
          <SectionHead
            n="5"
            title="Historique des recherches"
            desc="Chaque campagne garde ses offres, ses notes et ses envois. Les tableaux CSV se relisent dans un tableur, sans l’application."
          />
          <div className="wrap">
          {exportMsg && <p className="note" role="status">{exportMsg}</p>}
          {history.length === 0 ? (
            <div className="state">
              <h3>Aucune campagne enregistrée</h3>
              <p>Lancez une recherche : la campagne terminée reste dans ce projet.</p>
            </div>
          ) : (
            <ul className="rowlist">
              {[...history].reverse().map((r) => (
                <li key={r.id}>
                  <div className="run-line">
                    <div>
                      <b>{r.query}</b>
                      <p className="meta">
                        {new Date(Number(r.createdAt)).toLocaleDateString('fr-FR')} · {MODE_LABEL[r.mode] ?? r.mode} · {STATUS_LABEL[r.status] ?? r.status}
                      </p>
                      <div className="counts">
                        <span><b>{r.results.length}</b> offres notées</span>
                        <span><b>{r.appliedJobIds.length}</b> envoyées</span>
                        <span><b>{Math.round(Math.max(0, ...r.results.map((s) => s.score * 100)))}</b> meilleure note</span>
                      </div>
                    </div>
                    <div className="best" aria-label={`meilleure note ${Math.round(Math.max(0, ...r.results.map((s) => s.score * 100)))} sur 100`}>
                      {Math.round(Math.max(0, ...r.results.map((s) => s.score * 100)))}<i>/100</i>
                    </div>
                    <div className="row-actions">
                      <button className="small ghost" onClick={() => void exportTable('results', `notes-${r.id}.csv`, r.id)}>Exporter les notes</button>
                      <button className="small ghost" onClick={() => focus('search')}>Refaire la recherche</button>
                    </div>
                  </div>
                </li>
              ))}
            </ul>
          )}
          {history.length > 0 && (
            <div className="exportbar">
              <button className="small ghost" onClick={() => void exportTable('history', 'historique-gotowork.csv')}>Exporter l’historique (CSV)</button>
              <span>une ligne par campagne : date, mode, recherche, statut, résultats</span>
            </div>
          )}
          </div>
        </section>

        <section className="card" id="applications">
          <SectionHead
            n="4"
            title="Candidatures ({applications.length})"
            desc="L’état d’une candidature se change ici, et la liste part dans un tableau CSV."
          />
          <div className="wrap">
          {applications.length === 0 ? (
            <div className="state">
              <Mark kind="track" />
              <h3>Aucune candidature</h3>
              <p>Elles apparaîtront ici, avec le lien de l’offre. En mode « envoi après votre accord », elles n’apparaissent qu’après votre accord.</p>
            </div>
          ) : (
            <>
            <ul className="rowlist">
              {applications.map((a) => (
                <li key={a.id}>
                  {a.jobTitle} · {a.company}<br />
                  <span className="meta">{a.submittedAt ? new Date(Number(a.submittedAt)).toLocaleDateString('fr-FR') : ''}</span>
                  <div className="row-actions">
                    <div className="chips" aria-label={`Statut de la candidature ${a.jobTitle}`}>
                      {Object.entries(APP_STATUS_LABEL).map(([k, v]) => (
                        <button
                          key={k}
                          className="chip"
                          aria-pressed={a.status === k}
                          onClick={async () => {
                            const updated = await api.setApplicationStatus(a.id, k as ApplicationStatus);
                            setApplications((list) => list.map((x) => (x.id === updated.id ? updated : x)));
                          }}
                        >{v}</button>
                      ))}
                    </div>
                    <button className="small ghost" onClick={() => void api.openExternal(a.url)}>Voir l’offre</button>
                  </div>
                </li>
              ))}
            </ul>
            <div className="exportbar">
              <button className="small ghost" onClick={() => void exportTable('applications', 'candidatures-gotowork.csv')}>Exporter le suivi (CSV)</button>
              <span>une ligne par candidature : date, intitulé, société, état</span>
            </div>
            </>
          )}
          </div>
        </section>

        {ai && (
          <section className="card" id="review">
            <SectionHead n="Relecture IA" title="Ce que l’IA voit dans votre CV" desc="La lecture est celle d’un système de tri de CV : notes, ecarts, corrections proposées." />
            <div className="wrap">
            {ai.ok && ai.report ? (
              <>
                <p>{ai.report.verdict}</p>
                <p className="meta">Lecture ATS : {ai.report.atsScore}/100 — {ai.report.atsComment}</p>
                <ul className="journal">
                  {ai.report.recommendations.map((r) => <li key={r}>• {r}</li>)}
                </ul>
              </>
            ) : (
              <div className="state fail">
                <h3>L’IA n’a pas répondu</h3>
                <p>{ai.error}</p>
              </div>
            )}
            </div>
          </section>
        )}
      </main>

      <aside className={`copilot${copilotOpen ? ' open' : ''}`} id="copilot">
        <h2>Copilote</h2>
        <div className="body">
          {chat.length === 0 && (
            <div className="state">
              <h3>Que voulez-vous savoir ?</h3>
              <p className="meta">Le copilote connaît votre CV, votre dernière recherche et le nombre de candidatures de ce projet.</p>
              <div className="chips">
                {['Quelles offres collent le mieux à mon CV ?', 'Pourquoi cette offre n’est pas recommandée ?', 'Combien de candidatures ai-je envoyées ?'].map((q) => (
                  <button key={q} className="chip" onClick={() => void sendChat(q)}>{q}</button>
                ))}
              </div>
            </div>
          )}
          {chat.map((m, i) => <p className="turn" data-role={m.role} key={i}>{rich(m.content)}</p>)}
        </div>
        <div className="foot">
          <textarea ref={chatInputRef} id="chat" rows={3} value={chatDraft} onChange={(e) => setChatDraft(e.target.value)} placeholder="Une question sur votre recherche…" />
          <div className="row-actions">
            <button className="primary small" disabled={!chatDraft.trim()} onClick={() => void sendChat()}>Envoyer</button>
            <button className="ghost small" onClick={async () => { await api.chatReset(); setChat([]); }}>Nouvelle conversation</button>
          </div>
        </div>
      </aside>

      {settingsOpen && (
        <>
          <div className="scrim" onClick={() => setSettingsOpen(false)} />
          <section className="drawer" ref={drawerRef} aria-label="Réglages">
            <h2>Réglages</h2>
            <button className="ghost small" onClick={() => setSettingsOpen(false)}>Fermer <kbd>Échap</kbd></button>
            <div className="field" style={{ marginTop: 'var(--s3)' }}>
              <label htmlFor="p-name">Votre nom</label>
              <input id="p-name" value={profile?.fullName ?? ''} onChange={(e) => setProfile({ ...(profile ?? { fullName: '', email: '', phone: '', linkedinUrl: '', coverLetter: '' }), fullName: e.target.value })} />
            </div>
            <div className="field" style={{ marginTop: 'var(--s2)' }}>
              <label htmlFor="p-email">Email</label>
              <input id="p-email" value={profile?.email ?? ''} onChange={(e) => setProfile({ ...(profile ?? { fullName: '', email: '', phone: '', linkedinUrl: '', coverLetter: '' }), email: e.target.value })} />
            </div>
            <div className="row-actions">
              <button className="primary small" onClick={async () => { if (profile) { await api.profileSave(profile); } }}>Enregistrer</button>
            </div>

            <p className="eyebrow" style={{ marginTop: 'var(--s4)' }}>Confort de lecture</p>
            <div className="seg" role="radiogroup" aria-label="Densité de l’interface">
              <button className="radio" role="radio" aria-checked={density === 'airy'} onClick={() => setDensity('airy')}>Aéré</button>
              <button className="radio" role="radio" aria-checked={density === 'compact'} onClick={() => setDensity('compact')}>Resserré</button>
            </div>

            <p className="eyebrow" style={{ marginTop: 'var(--s4)' }}>IA</p>
            {providers.length > 0 && (
              <ul className="rowlist">
                {providers.map((p) => (
                  <li key={p.id}>
                    {p.label} · {p.model}<br />
                    <span className="meta">{p.baseUrl}</span>
                    <div className="row-actions">
                      <button className="small" onClick={async () => { await api.providerSetActive(p.id); setActiveId(p.id); setHealth(await api.activeProviderHealth()); }}>Utiliser</button>
                      <button className="small ghost" onClick={async () => { setHealth(await api.providerHealth(p.id)); }}>Tester</button>
                      <button className="small danger" onClick={async () => { await api.providerRemove(p.id); setProviders(await api.providerList()); setHealth(await api.activeProviderHealth()); }}>Retirer</button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
            {health && (
              <p className="meta" style={{ marginTop: 'var(--s2)' }}>
                {health.reachable ? ` joignable · ${health.models?.length ?? 0} modèle(s) disponible(s)` : ` pas joignable : ${health.error}`}
              </p>
            )}
            <div className="field" style={{ marginTop: 'var(--s3)' }}>
              <label htmlFor="p-label">Nom de l’IA</label>
              <input id="p-label" value={newProvider.label} onChange={(e) => setNewProvider({ ...newProvider, label: e.target.value })} placeholder="Strata local" />
            </div>
            <div className="field" style={{ marginTop: 'var(--s2)' }}>
              <label htmlFor="p-url">Adresse (base OpenAI-compatible)</label>
              <input id="p-url" value={newProvider.baseUrl} onChange={(e) => setNewProvider({ ...newProvider, baseUrl: e.target.value })} placeholder="http://localhost:8090/v1" aria-invalid={!isUrl(newProvider.baseUrl) && newProvider.baseUrl.length > 0} />
              {newProvider.baseUrl.length > 0 && !isUrl(newProvider.baseUrl) && (
                <p className="note" role="alert">L’adresse doit commencer par http:// ou https://</p>
              )}
            </div>
            <div className="field" style={{ marginTop: 'var(--s2)' }}>
              <label htmlFor="p-model">Modèle</label>
              <input id="p-model" value={newProvider.model} onChange={(e) => setNewProvider({ ...newProvider, model: e.target.value })} placeholder="swift-iq2_xs" />
            </div>
            <div className="row-actions" style={{ marginTop: 'var(--s2)' }}>
              <button className="primary small" disabled={!isUrl(newProvider.baseUrl) || !newProvider.model.trim()} onClick={async () => {
                const provider: ProviderConfig = { id: `prov_${Date.now()}`, kind: 'openai-compatible', label: newProvider.label || newProvider.model, baseUrl: newProvider.baseUrl, model: newProvider.model, apiKey: newProvider.apiKey || null, enabled: true };
                const probe = await api.providerProbeModels(provider);
                if (!probe.reachable) { setHealth(probe); }
                await api.providerSave(provider);
                await api.providerSetActive(provider.id);
                setProviders(await api.providerList());
                setActiveId(provider.id);
                setHealth(await api.activeProviderHealth());
                setNewProvider({ label: '', baseUrl: '', model: '', apiKey: '' });
              }}>Ajouter et tester</button>
            </div>
          </section>
        </>
      )}
    </div>
  );
}
