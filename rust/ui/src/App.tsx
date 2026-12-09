import { useEffect, useMemo, useRef, useState, type ReactNode, type RefObject } from 'react';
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
  rss: 'flux RSS', json: 'API JSON', 'france-travail': 'France Travail', 'local-file': 'fichier d’offres', linkedin: 'LinkedIn',
};
const KIND_LONG: Record<string, string> = {
  rss: 'Flux RSS / Atom', json: 'API JSON', 'france-travail': 'France Travail',
  'local-file': 'Fichier d’offres (lecture Scrapling)',
  linkedin: 'LinkedIn (page d’invité, sans compte)',
};
const KIND_HINT: Record<string, string> = {
  rss: 'Le flux est relu à chaque recherche. Une URL de flux, en https.',
  json: 'Une API JSON d’offres. Les champs titre, société, lieu, description sont lus.',
  'france-travail': 'L’API officielle de France Travail. Il faut un compte (identifiant et clé).',
  'local-file': 'Le fichier écrit par scripts/scrape_offres.py. Il est relu à chaque recherche, sans réseau.',
  linkedin: 'La page d’invité de LinkedIn, sans compte. Le champ adresse porte la zone, écrite comme LinkedIn l’écrit : « Paris, France », « Berlin, Allemagne ». La recherche tapée sert de mot-clé.',
};
// le mode se dit par ce qu'il fait, pas par le nom d'un seuil
const MODE_LABEL: Record<string, string> = {
  basic: 'Recommandations',
  hybrid: 'Après votre accord',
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

// les destinations du poste, dans l'ordre du flux : CV → sources → recherche → résultats → candidatures
const SECTIONS = [
  { id: 'cv', label: 'CV' },
  { id: 'sources', label: 'Sources' },
  { id: 'search', label: 'Recherche' },
  { id: 'results', label: 'Résultats' },
  { id: 'applications', label: 'Candidatures' },
  { id: 'gaps', label: 'Compétences' },
  { id: 'history', label: 'Historique' },
];

function isUrl(v: string) { return /^https?:\/\//.test(v.trim()); }

/** Le tiroir et le panneau gardent le clavier à l'intérieur, puis rendent le focus à l'élément qui les a ouverts. */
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

/** Une seule tête par section : l'étiquette courte dit où l'on est, le titre dit ce que la section fait. */
function SectionHead({ tag, title, desc, live }: { tag: string; title: string; desc?: string; live?: boolean }) {
  return (
    <div className="section-head">
      <p className="eyebrow" aria-live={live ? 'polite' : undefined}>
        <span className="num">{tag}</span>
      </p>
      <h2>{title}</h2>
      {desc && <p className="hint">{desc}</p>}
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
  const [pipe, setPipe] = useState<{ gaps: [string, number][]; silent: string[]; followupDays: number } | null>(null);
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
  // couche de filtrage des offres : télétravail/hybride, sans titre senior, salaire minimum
  const [remoteOrHybrid, setRemoteOrHybrid] = useState(true);
  const [noSeniorTitle, setNoSeniorTitle] = useState(true);
  const [minSalaryK, setMinSalaryK] = useState('');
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
  const [guideHidden, setGuideHidden] = useState<boolean>(() => localStorage.getItem('gtw-guide-hidden') === 'yes');
  const [activeSection, setActiveSection] = useState('search');
  const [navOpen, setNavOpen] = useState(false);

  const chatInputRef = useRef<HTMLTextAreaElement | null>(null);
  const commandRef = useRef<HTMLInputElement | null>(null);
  const drawerRef = useRef<HTMLElement | null>(null);
  const copilotRef = useRef<HTMLElement | null>(null);
  const navRef = useRef<HTMLElement | null>(null);
  const rowRefs = useRef<(HTMLLIElement | null)[]>([]);

  useTrap(drawerRef, settingsOpen);
  useTrap(copilotRef, copilotOpen);
  useTrap(navRef, navOpen);

  useEffect(() => {
    document.documentElement.dataset.density = density;
    localStorage.setItem('gtw-density', density);
  }, [density]);

  useEffect(() => {
    localStorage.setItem('gtw-guide-hidden', guideHidden ? 'yes' : 'no');
  }, [guideHidden]);

  useEffect(() => {
    void (async () => {
      setCv(await api.cvGet());
      setProviders(await api.providerList());
      setProfile(await api.profileGet());
      setSources(await api.sourceList());
      setApplications(await api.applications());
      setHistory(await api.historyList());
      setPipe(await api.pipeline());
      setHealth(await api.activeProviderHealth());
      const active = await api.providerList();
      setActiveId(active.find((p) => p.enabled)?.id ?? null);
    })();
    const offStatus = api.onSearchStatus((r) => {
      rowRefs.current = [];
      setShown(PAGE);
      setRun(r);
      // la campagne terminee est relue depuis le projet : l'historique a l'ecran
      if (r.status === 'done' || r.status === 'error') {
        void api.historyList().then(setHistory);
        void api.pipeline().then(setPipe);
      }
    });
    const offApproval = api.onSearchApproval((a) => {
      setRun((prev) => (prev ? { ...prev, pendingApproval: { jobId: a.jobId, title: a.title, company: a.company } } : prev));
    });
    return () => { void offStatus; void offApproval; };
  }, []);

  // la nav locale marque la section lue : un trait et une graisse, pas une couleur seule
  const visibles = useRef(new Map<string, number>());
  useEffect(() => {
    // la section lue est celle qui occupe l'ecran : une carte de 3000 px a un
    // intersectionRatio de 0,26 alors qu'elle remplit la fenetre
    const io = new IntersectionObserver((entries) => {
      const vh = window.innerHeight;
      for (const e of entries) {
        const r = e.boundingClientRect;
        visibles.current.set(e.target.id, Math.max(0, Math.min(r.bottom, vh) - Math.max(r.top, 0)));
      }
      setActiveSection((prev) => {
        let best = prev;
        let bestPx = 0;
        for (const s of SECTIONS) {
          const px = visibles.current.get(s.id) ?? 0;
          if (px > bestPx) { bestPx = px; best = s.id; }
        }
        return best;
      });
    }, { threshold: [0, 0.25, 0.5] });
    for (const s of SECTIONS) {
      const el = document.getElementById(s.id);
      if (el) io.observe(el);
    }
    return () => io.disconnect();
  }, [run, applications]);

  const aiAvailable = providers.length > 0 && health?.reachable === true;
  const aiModel = health?.models?.[0] ?? providers.find((p) => p.id === activeId)?.model;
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

  const pending = run?.pendingApproval ?? null;
  // la ligne qui attend l'accord doit être à l'écran : elle porte l'action
  const pendingIndex = pending ? ordered.findIndex((s) => s.jobId === pending.jobId) : -1;
  const visibleCount = pendingIndex >= 0 ? Math.max(shown, pendingIndex + 1) : shown;
  const visible = ordered.slice(0, visibleCount);
  const rest = ordered.length - visible.length;

  const missing = [
    { id: 'cv', label: 'Votre CV', done: cvReady, target: 'cv', cta: 'choisir un fichier' },
    { id: 'offers', label: 'Des offres', done: offersReady, target: 'search', cta: 'coller des offres' },
    { id: 'search', label: 'La recherche', done: run !== null, target: 'search', cta: 'lancer la recherche' },
  ].filter((s) => !s.done);

  const actions: Action[] = [
    { id: 'search', label: 'Lancer la recherche', hint: 'Ctrl+Entrée', run: () => void runSearch() },
    { id: 'cv', label: 'Choisir un fichier de CV', run: () => void pickCv() },
    { id: 'ai', label: 'Relire le CV avec l’IA', run: () => void reviewCv() },
    { id: 'offers', label: 'Ajouter une source d’offres', run: () => focus('sources') },
    { id: 'track', label: 'Aller aux candidatures', run: () => focus('applications') },
    { id: 'history', label: 'Aller à l’historique des recherches', run: () => focus('history') },
    { id: 'last', label: 'Relire la dernière campagne', run: () => { const r = history[history.length - 1]; if (r) { setRun(r); setShown(PAGE); requestAnimationFrame(() => focus('results')); } } },
    { id: 'export', label: 'Exporter les résultats en tableau CSV', run: () => run && void exportTable('results', `notes-${run.id}.csv`, run.id) },
    { id: 'chat', label: 'Poser une question au copilote', run: () => { setCopilotOpen(true); } },
    { id: 'settings', label: 'Ouvrir les réglages', hint: 'Ctrl+,', run: () => setSettingsOpen(true) },
    { id: 'theme', label: `Basculer en thème ${theme === 'light' ? 'sombre' : 'clair'}`, hint: 'Ctrl+Shift+T', run: toggleTheme },
    { id: 'density', label: `Mettre l’interface ${density === 'airy' ? 'resserrée' : 'aérée'}`, run: () => setDensity(density === 'airy' ? 'compact' : 'airy') },
    { id: 'clear', label: 'Retirer le CV du projet', run: async () => { await api.cvClear(); setCv(null); setAi(null); setHighlights(null); } },
  ].filter((a) => {
    if (a.id === 'last') return history.length > 0;
    if (a.id === 'search') return searchReady;
    if (a.id === 'ai') return cvReady && aiAvailable;
    if (a.id === 'export') return run !== null && run.results.length > 0;
    if (a.id === 'chat') return aiAvailable;
    if (a.id === 'clear') return cvReady;
    return true;
  });

  const filtered = actions.filter((a) => a.label.toLowerCase().includes(paletteQuery.toLowerCase()));

  // le rail d'outils : chaque outil nomme une action et une ligne dit où il mène
  const scoredCount = run?.results.length ?? (history.length > 0 ? history[history.length - 1].results.length : 0);
  const activeProviderLabel = providers.find((p) => p.id === activeId)?.label;
  const tools = [
    { id: 'search', name: 'Recherche', desc: 'Décrire le poste et noter les offres du projet.', on: activeSection === 'search', disabled: false, why: '', run: () => focus('search') },
    { id: 'campaign', name: 'Campagne', desc: 'Lancer la campagne : sources lues, offres notées, envois selon le mode choisi.', on: false, disabled: false, why: '', run: () => void runSearch() },
    { id: 'sources', name: 'Sources', desc: 'Brancher les flux et fichiers d’où les offres sont lues.', on: activeSection === 'sources', disabled: false, why: '', run: () => focus('sources') },
    { id: 'cv', name: 'CV', desc: 'Le document avec lequel chaque offre est notée.', on: activeSection === 'cv', disabled: false, why: '', run: () => focus('cv') },
    { id: 'applications', name: 'Candidatures', desc: 'Suivre l’état de chaque envoi et les relances dues.', on: activeSection === 'applications', disabled: false, why: '', run: () => focus('applications') },
    { id: 'copilot', name: 'Copilot', desc: 'Poser une question sur le CV et la recherche en cours.', on: false, disabled: false, why: '', run: () => setCopilotOpen(true) },
    { id: 'export', name: 'Export', desc: 'Écrire la dernière campagne en tableau CSV.', on: false, disabled: !(run !== null && run.results.length > 0), why: 'Aucune campagne à exporter : lancez une recherche, le CSV s’écrira ici.', run: () => { if (run) void exportTable('results', `notes-${run.id}.csv`, run.id); } },
    { id: 'settings', name: 'Réglages', desc: 'L’adresse d’envoi, le fournisseur IA, l’affichage.', on: false, disabled: false, why: '', run: () => setSettingsOpen(true) },
  ];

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
      setBusy('Aucun CV dans le projet — chargez-le depuis « Votre CV ».');
      return;
    }
    // la ligne d'attente dit ce qui se lit, pas « loading »
    setBusy('Lecture des sources, puis notation des offres…');
    try {
      const result = await api.runSearch({
        mode, query,
        manualBlob: manualBlob.trim() ? manualBlob : undefined,
        cv,
        location: { country: country.trim() || undefined, region: region.trim() || undefined },
        filters: {
          remoteOrHybrid,
          noSeniorTitle,
          minSalaryK: minSalaryK.trim() ? Number(minSalaryK) : null,
        },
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
    setNavOpen(false);
    const el = document.getElementById(target);
    el?.scrollIntoView({ behavior: 'smooth', block: 'start' });
    // une navigation choisie marque sa destination : le trait suit l'action, pas l'inertie
    if (SECTIONS.some((s) => s.id === target)) setActiveSection(target);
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

  return (
    <div className="app">
      <header className="masthead">
        {/* le lien d'evitement est le premier enfant de l'en-tete, dans la langue de la page */}
        <a className="skip-link" href="#top">Aller au travail</a>
        <div className="wrap masthead-inner">
          {/* a la largeur d'un telephone : le menu est un bouton, pas une colonne qu'on ne voit pas.
             aria-expanded est retire : la role menubutton fait passer le clic par
             ExpandCollapse, qui ne declenche pas l'evenement DOM */}
          <button
            className="burger ghost"
            aria-label="Ouvrir le menu de navigation"
            onClick={() => setNavOpen(true)}
          >
            <span className="burger-bars" aria-hidden />
            Menu
          </button>
          <div className="wordmark">Go<span>To</span>Work</div>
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
          {/* l'etat de l'IA est une ligne d'information, pas un bouton en relief */}
          <p className="status" data-state={health?.reachable ? 'ok' : 'fail'}>
            <span className="dot" aria-hidden />
            {health?.reachable ? `IA · ${aiModel} · connectée` : 'IA non réglée'}
            <button className="linklike" onClick={() => setSettingsOpen(true)}>
              {health?.reachable ? 'voir' : 'régler'}
            </button>
          </p>
          <nav className="utility" aria-label="Réglages de l'application">
            <button className="ghost" onClick={() => setCopilotOpen(true)}>Copilote</button>
            <button className="ghost" onClick={() => setSettingsOpen(true)}>Réglages <kbd>Ctrl+,</kbd></button>
            <button className="ghost" onClick={toggleTheme}>Thème {theme === 'light' ? 'sombre' : 'clair'} <kbd>Ctrl+Shift+T</kbd></button>
          </nav>
        </div>
        {/* le poste de travail : qui envoie, avec quoi, et ce qui a été mesuré */}
        <div className="wrap">
          <dl className="desk">
            <div>
              <dt>Projet</dt>
              <dd>GoToWork</dd>
            </div>
            <div>
              <dt>Envois depuis</dt>
              <dd>{profile?.email ? profile.email : <button className="linklike" onClick={() => setSettingsOpen(true)}>adresse non réglée — la saisir dans les réglages</button>}</dd>
            </div>
            <div>
              <dt>Fournisseur IA</dt>
              <dd>{health?.reachable ? `${activeProviderLabel ?? 'IA active'} · ${aiModel ?? 'modèle non lu'}` : <button className="linklike" onClick={() => setSettingsOpen(true)}>aucun fournisseur joignable — ouvrir les réglages</button>}</dd>
            </div>
            <div>
              <dt>Offres notées</dt>
              <dd><span className="num">{scoredCount}</span></dd>
            </div>
            <div>
              <dt>Candidatures envoyées</dt>
              <dd><span className="num">{applications.length}</span></dd>
            </div>
            <div>
              <dt>Recherches lancées</dt>
              <dd><span className="num">{history.length}</span></dd>
            </div>
          </dl>
        </div>
      </header>

      {/* le menu de la fenetre etroite : les destinations, la position, les reglages.
          Une destination vide dit sa cause, pas une liste d'objets sans sens */}
      {navOpen && (
        <>
          <div className="scrim" onClick={() => setNavOpen(false)} />
          <section className="panel nav-drawer" ref={navRef} role="dialog" aria-modal="true" aria-label="Navigation">
            <div className="panel-head">
              <h2>Où aller ?</h2>
              <button className="icon" aria-label="Fermer le menu" onClick={() => setNavOpen(false)}>✕</button>
            </div>
            <div className="panel-body">
              <p className="identity">{cv ? cv.contact.name ?? 'CV sans nom détecté' : 'aucun CV'} </p>
              <p className="identity-sub">{cv ? cv.title ?? 'intitulé non détecté' : 'chargez-le depuis le menu des réglages'} · zone : {region || 'sans zone'}</p>
              <button className="nav-item" onClick={() => { setNavOpen(false); focus('cv'); }}>Votre CV</button>
              <button className="nav-item" onClick={() => { setNavOpen(false); focus('sources'); }}>Sources d’offres</button>
              <button className="nav-item" onClick={() => { setNavOpen(false); focus('search'); }}>Recherche</button>
              {run ? (
                <button className="nav-item" onClick={() => focus('results')}>Résultats de cette recherche</button>
              ) : history.length > 0 ? (
                <button className="nav-item" onClick={() => { const r = history[history.length - 1]; setRun(r); setShown(PAGE); requestAnimationFrame(() => focus('results')); }}>Ouvrir la dernière campagne</button>
              ) : (
                <p className="state"><span>Aucun résultat à ouvrir.</span><span>Une recherche n'a pas encore été lancée dans ce projet.</span></p>
              )}
              <button className="nav-item" onClick={() => focus('applications')}>Candidatures</button>
              <button className="nav-item" onClick={() => focus('gaps')}>Ce qui manque le plus</button>
              <button className="nav-item" onClick={() => focus('history')}>Historique des recherches</button>
            </div>
            <div className="panel-foot">
              <button className="ghost" onClick={() => { setNavOpen(false); setCopilotOpen(true); }}>Copilote</button>
              <button className="ghost" onClick={() => { setNavOpen(false); setSettingsOpen(true); }}>Réglages</button>
              <button className="ghost" onClick={() => { toggleTheme(); }}>Thème {theme === 'light' ? 'sombre' : 'clair'}</button>
            </div>
          </section>
        </>
      )}

      {/* le rail d'outils : chaque outil est nommé et dit ce qu'il fait, dans l'ordre du flux */}
      <nav className="rail" aria-label="Outils">
        <p className="rail-title">Outils</p>
        {tools.map((t) => (
          /* la description vit à côté du bouton, pas dans : la hauteur du bouton
             suit son texte, celle de la description suit la sienne */
          <div className="tool" key={t.id} aria-current={t.on ? 'true' : undefined}>
            <button className="tool-name" onClick={t.run} disabled={t.disabled} title={t.why || undefined}>
              {t.name}
            </button>
            <p className="tool-desc">{t.desc}</p>
          </div>
        ))}
        <div className="rail-foot">
          <button className="ghost small" onClick={toggleTheme}>Thème {theme === 'light' ? 'sombre' : 'clair'}</button>
          <button className="ghost small" onClick={() => setDensity(density === 'airy' ? 'compact' : 'airy')}>Affichage {density === 'airy' ? 'resserré' : 'aéré'}</button>
        </div>
      </nav>

      <main className="surface" id="top">
        <nav className="localnav" aria-label="Sections du poste de travail">
          {SECTIONS.map((s) => (
            <a key={s.id} href={`#${s.id}`} aria-current={activeSection === s.id ? 'true' : undefined} className={activeSection === s.id ? 'on' : ''}>
              {s.label}
            </a>
          ))}
        </nav>

        {/* la premiere fois se dit en une carte, sans se superposer a rien */}
        {missing.length > 0 && !guideHidden && (
          <section className="card guide">
            <SectionHead tag="Démarrer" title={`Il manque ${missing.length} élément(s) avant la première recherche`} />
            <ol className="guide-list">
              {missing.map((m) => (
                <li key={m.id}>
                  <span>{m.label}</span>
                  <button className="linklike" onClick={() => { focus(m.target); if (m.id === 'cv') void pickCv(); }}>{m.cta}</button>
                </li>
              ))}
            </ol>
            <button className="small ghost" onClick={() => setGuideHidden(true)}>Cacher ce guide</button>
          </section>
        )}

        <section className="card" id="cv">
          <SectionHead
            tag="CV"
            title={cv ? 'Votre CV est prêt' : 'Ajouter votre CV'}
            desc={cv ? undefined : 'Il sert à noter les offres. Il reste sur votre machine : l’IA ne le voit que si vous demandez une relecture.'}
          />
          <div className="wrap">
            {cv ? (
              <>
                <p className="identity">{cv.contact.name ?? 'CV sans nom détecté'}</p>
                <p className="identity-sub">{cv.title ?? 'Intitulé non détecté'} · niveau {cv.seniority} · zone : {region || 'sans zone'}</p>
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
                  <button className="small ghost" onClick={() => void reviewCv()} disabled={!aiAvailable}>Relire avec l’IA</button>
                  <button className="small ghost" onClick={() => void pickCv()}>Changer de fichier</button>
                </div>
              </>
            ) : (
              <div className="state">
                <h3>Pas de CV dans ce projet</h3>
                <p>Le CV reste sur votre machine. Il n’est envoyé à l’IA que si vous demandez une relecture.</p>
                <button className="primary" onClick={() => void pickCv()}>Choisir un fichier (.pdf, .docx, .txt, .md)</button>
              </div>
            )}
          </div>
        </section>

        <section className="card" id="sources">
          <SectionHead
            tag="Sources"
            title="Donner des offres à GoToWork"
            desc="Un flux se relit à chaque recherche. Un fichier d’offres écrit par le script de lecture se lit aussi, sans réseau."
          />
          <div className="wrap">
            {sources.length > 0 && (
              <ul className="rowlist">
                {sources.map((s) => (
                  <li key={s.id}>
                    <b>{s.label}</b> · {KIND_LABEL[s.kind ?? 'rss'] ?? s.kind}<br />
                    <span className="meta">{s.url}</span>
                    <div className="row-actions">
                      <button className="small danger" onClick={async () => { await api.sourceRemove(s.id); setSources(await api.sourceList()); }}>Retirer</button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
            <div className="field">
              <label htmlFor="source-label">Nom de la source</label>
              <input id="source-label" value={newSource.label} onChange={(e) => setNewSource({ ...newSource, label: e.target.value })} placeholder="Flux d’une entreprise" />
            </div>
            <div className="field">
              <span className="label" id="source-kind-label">Type de source</span>
              <div className="chips" role="group" aria-labelledby="source-kind-label">
                {(['linkedin', 'rss', 'json', 'france-travail', 'local-file'] as const).map((k) => (
                  <button key={k} className="chip" aria-pressed={newSource.kind === k} aria-label={KIND_LONG[k]}
                    onClick={() => setNewSource({ ...newSource, kind: k })}>{KIND_LABEL[k]}</button>
                ))}
              </div>
              <p className="hint">{KIND_HINT[newSource.kind]}</p>
            </div>
            <div className="field">
              <label htmlFor="source-url">{newSource.kind === 'local-file' ? 'Chemin du fichier' : newSource.kind === 'linkedin' ? 'Zone, comme LinkedIn l’écrit' : 'URL'}</label>
              <input id="source-url" value={newSource.url} onChange={(e) => setNewSource({ ...newSource, url: e.target.value })}
                placeholder={newSource.kind === 'local-file' ? 'Chemin écrit par scripts/scrape_offres.py' : newSource.kind === 'linkedin' ? 'La zone, telle que LinkedIn l’écrit' : 'Adresse du flux, en https'} />
              {newSource.kind === 'local-file' && (
                <button className="small ghost" onClick={async () => { const p = await api.pickJsonFile(); if (p) setNewSource({ ...newSource, url: p }); }}>Choisir le fichier</button>
              )}
              {newSource.kind === 'linkedin' && (
                <div className="chips" role="group" aria-label="Zones proposées">
                  {['Paris, France', 'Lyon, France', 'Berlin, Allemagne'].map((z) => (
                    <button key={z} className="chip" aria-pressed={newSource.url === z} onClick={() => setNewSource({ ...newSource, url: z })}>{z}</button>
                  ))}
                </div>
              )}
            </div>
            <div className="row-actions">
              <button className="small ghost" disabled={!newSource.label.trim() || !newSource.url.trim()} onClick={async () => {
                await api.sourceSave({ id: `src_${Date.now()}`, label: newSource.label, url: newSource.url, kind: newSource.kind as JobSourceConfig['kind'] });
                setSources(await api.sourceList());
                setNewSource({ label: '', url: '', kind: 'rss' });
              }}>Ajouter la source</button>
            </div>
            {sources.length === 0 && (
              <div className="state">
                <h3>Aucune source d’offres</h3>
                <p>Coller des offres dans la zone de recherche suffit pour une campagne. Une source reste entre les campagnes.</p>
              </div>
            )}
          </div>
        </section>

        <section className="card" id="search">
          <SectionHead tag="Recherche" title="Lancer une recherche" />
          <div className="wrap">
            <div className="field">
              <label htmlFor="query">Que cherchez-vous ?</label>
              <input id="query" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="intitulé, technologie, langue du projet…" />
            </div>
            <div className="field">
              <span className="label" id="mode-label">Mode d’envoi</span>
              {/* trois choix, tous visibles : la decision se prend sans ouvrir une liste */}
              <div className="seg" role="group" aria-labelledby="mode-label">
                {Object.entries(MODE_LABEL).map(([k, v]) => (
                  <button key={k} className="radio" aria-pressed={mode === k} onClick={() => setMode(k as SearchMode)}>{v}</button>
                ))}
              </div>
              <p className="hint">{MODE_HINT[mode]}</p>
              <details>
                <summary>Seuils internes de ce mode</summary>
                <p className="hint">{MODE_TECH[mode]}</p>
              </details>
            </div>
            <div className="field">
              <span className="label">Zone géographique</span>
              <div className="grid2">
                <div className="field">
                  <label htmlFor="region">Ville ou région</label>
                  <input id="region" value={region} onChange={(e) => setRegion(e.target.value)} placeholder="Paris" />
                </div>
                <div className="field">
                  <label htmlFor="country">Pays</label>
                  <input id="country" value={country} onChange={(e) => setCountry(e.target.value)} placeholder="France" />
                </div>
              </div>
              <div className="chips" aria-label="Zone géographique habituelle">
                {PRESETS.map((p) => (
                  <button key={p.label} className="chip" data-on={p.region === region ? 'yes' : 'no'} onClick={() => { setCountry(p.country); setRegion(p.region); }}>{p.label}</button>
                ))}
              </div>
            </div>
            <div className="field">
              <span className="label">Critères de candidature</span>
              <p className="hint">Ces critères écartent les offres avant la notation — une offre écartée n'est jamais proposée à postuler.</p>
              <div className="chips" role="group" aria-label="Critères de candidature">
                <button className="chip" aria-pressed={remoteOrHybrid} data-on={remoteOrHybrid ? 'yes' : 'no'} onClick={() => setRemoteOrHybrid(!remoteOrHybrid)}>Télétravail ou hybride</button>
                <button className="chip" aria-pressed={noSeniorTitle} data-on={noSeniorTitle ? 'yes' : 'no'} onClick={() => setNoSeniorTitle(!noSeniorTitle)}>Sans titre senior</button>
              </div>
              <div className="field">
                <label htmlFor="salary">Salaire minimum annoncé (K€ par an, vide = indifférent)</label>
                <input id="salary" value={minSalaryK} onChange={(e) => setMinSalaryK(e.target.value.replace(/\D/g, '').slice(0, 3))} inputMode="numeric" placeholder="34" />
              </div>
            </div>
            <div className="field">
              <label htmlFor="manual">Coller des offres (une par bloc : Intitulé | Société | Lieu | url puis la description)</label>
              <textarea id="manual" rows={5} value={manualBlob} onChange={(e) => setManualBlob(e.target.value)} placeholder="Développeur Full Stack | Basikon | Paris | https://fr.linkedin.com/jobs/view/…" />
            </div>

            {/* la seule action primaire de l'ecran, au bas du champ qu'elle utilise */}
            <div className="cta">
              <button className="primary" onClick={() => void runSearch()} disabled={!searchReady}>Lancer la recherche</button>
              <kbd>Ctrl+Entrée</kbd>
            </div>

            {busy && busy.startsWith('Lecture') && (
              <div aria-label="Recherche en cours" aria-live="polite">
                <p className="hint">{busy}</p>
                {[0, 1, 2].map((i) => <div key={i} className="skeleton-row"><span className="skeleton" style={{ width: `${55 + i * 15}%` }} /></div>)}
              </div>
            )}

            {!searchReady && (
              <div className="state warn">
                <h3>Il manque {cvReady ? 'des offres' : 'un CV'}</h3>
                <p>{cvReady ? 'Collez des offres ci-dessus, ou ajoutez une source dans « Sources ».' : 'Choisissez votre CV dans « Votre CV ».'}</p>
              </div>
            )}

            {busy && !busy.startsWith('Lecture') && (
              <div className="state fail" role="alert">
                <h3>{busy}</h3>
                <p>Vérifiez l’adresse du modèle dans les réglages.</p>
                <button className="small ghost" onClick={() => setSettingsOpen(true)}>Ouvrir les réglages</button>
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
              tag="Résultats"
              title={run.results.length === 0 ? 'Aucune offre ne garde la zone demandée' : 'Offres classées'}
              desc={run.results.length === 0 ? undefined : 'La note dit la correspondance. ↑ / ↓ lisent la liste, Entrée ouvre l’offre.'}
              live
            />
            <div className="wrap">
              <p className="countline" aria-live="polite">
                <b>{run.results.length}</b> offre(s) · statut : {STATUS_LABEL[run.status] ?? run.status} ·
                {run.jobs.length} offre(s) sur les sources consultées
              </p>
              {run.results.length === 0 ? (
                <div className="state">
                  <h3>Rien à lire ici</h3>
                  <p>Le filtre géographique garde {run.jobs.length} offre(s) sur les flux consultés. Élargissez la zone, ou collez d’autres offres.</p>
                  <button className="small ghost" onClick={() => focus('search')}>Élargir la zone</button>
                </div>
              ) : (
                <>
                  <div className="sortbar">
                    <span className="label">Trier par</span>
                    <div className="seg" role="group" aria-label="Ordre des résultats">
                      {([['score', 'la note'], ['title', 'l’intitulé'], ['company', 'la société']] as const).map(([k, v]) => (
                        <button key={k} className="radio" aria-pressed={sort === k} onClick={() => setSort(k)}>{v}</button>
                      ))}
                    </div>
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
                      const asks = pending?.jobId === score.jobId;
                      return (
                        <li
                          className="result"
                          key={score.jobId}
                          role="option"
                          aria-selected={i === 0}
                          aria-label={`${job?.title} chez ${job?.company}, note ${Math.round(score.score * 100)} sur 100`}
                          data-asks={asks ? 'yes' : undefined}
                          tabIndex={0}
                          ref={(el) => { rowRefs.current[i] = el; }}
                          data-url={job?.url}
                        >
                          <div className="score-col">
                            <div className="score" title={`${score.reasons.join(' ')}${score.skillGaps.length ? ' · il manque : ' + score.skillGaps.slice(0, 5).join(', ') : ''}`}>
                              {Math.round(score.score * 100)}<i>/100</i>
                            </div>
                            <span className="score-bar" aria-hidden><i style={{ width: `${Math.round(score.score * 100)}%` }} /></span>
                          </div>
                          <div className="text-col">
                            <h3>{job?.title}</h3>
                            <p className="meta">{job?.company} · {job?.location} · {job?.source}</p>
                            <p className="explain">{score.reasons.join(' ')}</p>
                            {score.skillGaps.length > 0 && <p className="note">Il manque : {score.skillGaps.slice(0, 5).join(', ')}</p>}
                            {job && bandGap(job.requiredSeniority, cv?.seniority ?? 'mid') !== 0 && (
                              <p className="note">Écart de séniorité : {bandGap(job.requiredSeniority, cv!.seniority)} cran(s).</p>
                            )}
                            {/* l'accord porte l'action de la ligne, sur la ligne */}
                            {asks ? (
                              <div className="approval" role="alert">
                                <p>GoToWork veut envoyer cette candidature. Rien ne part sans votre accord.</p>
                                <div className="row-actions">
                                  <button className="primary" onClick={() => void api.searchApprove(run!.id, pending!.jobId, true)}>Envoyer</button>
                                  <button className="ghost" onClick={() => void api.searchApprove(run!.id, pending!.jobId, false)}>Ne pas envoyer</button>
                                </div>
                              </div>
                            ) : (
                              <div className="row-actions">
                                <button className="small ghost" onClick={() => job && void api.openExternal(job.url)}>Voir l’offre</button>
                              </div>
                            )}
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

        <section className="card" id="applications">
          <SectionHead
            tag="Candidatures"
            title={`Suivre vos candidatures (${applications.length})`}
            desc={applications.length === 0 ? undefined : "L'état d'une candidature se change ici, et la liste part dans un tableau CSV."}
          />
          <div className="wrap">
            {applications.length === 0 ? (
              <div className="state">
                <h3>Aucune candidature</h3>
                <p>Elles apparaîtront ici, avec le lien de l’offre. En mode « envoi après votre accord », elles n’apparaissent qu’après votre accord.</p>
              </div>
            ) : (
              <>
                {/* l'adresse donnee aux formulaires est celle du profil, pas une invention */}
                <p className="usedline">
                  Adresse donnée aux formulaires :{' '}
                  {profile?.email ? (
                    <>
                      <b>{profile.email}</b>{' '}
                      <button className="small ghost" onClick={() => void navigator.clipboard.writeText(profile.email)}>Copier</button>
                    </>
                  ) : (
                    <span>à régler dans Réglages, sinon l’adresse lue dans le CV est utilisée</span>
                  )}
                </p>
                {pipe && pipe.silent.length > 0 && (
                  <p className="usedline" role="status">
                    {pipe.silent.length} candidature{pipe.silent.length > 1 ? 's' : ''} envoyée{pipe.silent.length > 1 ? 's' : ''} depuis plus de {pipe.followupDays} jours sans réponse :
                    {' '}une relance courte suffit, elle se rédige avec les seuls éléments déjà envoyés.
                  </p>
                )}
                <ul className="rowlist">
                  {applications.map((a) => (
                    <li key={a.id}>
                      <b>{a.jobTitle}</b> · {a.company}<br />
                      <span className="meta">{a.submittedAt ? new Date(Number(a.submittedAt)).toLocaleDateString('fr-FR') : ''}{a.email ? ` · envoyée avec ${a.email}` : ''}</span>
                      {pipe?.silent.includes(a.id) && <span className="badge">à relancer</span>}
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

        <section className="card" id="gaps">
          <SectionHead
            tag="Compétences"
            title="Ce qui manque le plus"
            desc="Les compétences demandées que votre CV ne cite pas, toutes campagnes confondues. C'est un constat, pas une note : rien n'est envoyé ni décidé ici."
          />
          <div className="wrap">
            {!pipe || pipe.gaps.length === 0 ? (
              <div className="state">
                <h3>Rien à compter pour l'instant</h3>
                <p>Lancez une recherche : les compétences manquantes les plus demandées s'afficheront ici, avec leur nombre d'offres.</p>
              </div>
            ) : (
              <ul className="chips" aria-label="Compétences manquantes les plus demandées">
                {pipe.gaps.map(([g, n]) => (
                  <li className="chip" key={g}>{g} × {n}</li>
                ))}
              </ul>
            )}
          </div>
        </section>

        <section className="card" id="history">
          <SectionHead
            tag="Historique"
            title="Revoir vos campagnes"
            desc="Chaque campagne garde ses offres, ses notes et ses envois. Les tableaux CSV se relisent dans un tableur, sans l’application."
          />
          <div className="wrap">
            {exportMsg && <p className="note" role="status">{exportMsg}</p>}
            {history.length === 0 ? (
              <div className="state">
                <h3>Aucune campagne enregistrée</h3>
                <p>Lancez une recherche : la campagne terminée reste dans ce projet.</p>
                <button className="small ghost" onClick={() => focus('search')}>Lancer une recherche</button>
              </div>
            ) : (
              <ul className="rowlist">
                {[...history].reverse().map((r) => (
                  <li key={r.id}>
                    <div className="run-line">
                      <div>
                        <b>{r.query || 'sans mot recherché'}</b>
                        <p className="meta">
                          {new Date(Number(r.createdAt)).toLocaleDateString('fr-FR')} · {MODE_LABEL[r.mode] ?? r.mode} · {STATUS_LABEL[r.status] ?? r.status}
                        </p>
                        <div className="counts">
                          <span><b>{r.results.length}</b> offres notées</span>
                          <span><b>{r.appliedJobIds.length}</b> envoyées</span>
                        </div>
                      </div>
                      <div className="best" aria-label={`meilleure note ${Math.round(Math.max(0, ...r.results.map((s) => s.score * 100)))} sur 100`}>
                        {Math.round(Math.max(0, ...r.results.map((s) => s.score * 100)))}<i>/100</i>
                      </div>
                      <div className="row-actions">
                        {/* une campagne enregistree s'ouvre : les resultats se relisent
                            dans la surface de travail, la nav locale a un vrai destinataire */}
                        <button className="small ghost" onClick={() => { setRun(r); setShown(PAGE); requestAnimationFrame(() => focus('results')); }}>Ouvrir les résultats</button>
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

        {ai && (
          <section className="card" id="review">
            <SectionHead tag="Relecture" title="Ce que l’IA voit dans votre CV" />
            <div className="wrap">
              {ai.ok && ai.report ? (
                <>
                  <p className="verdict">{ai.report.verdict}</p>
                  <p className="meta">Lecture ATS : {ai.report.atsScore}/100 — {ai.report.atsComment}</p>
                  <ul className="journal">
                    {ai.report.recommendations.map((r) => <li key={r}>• {r}</li>)}
                  </ul>
                </>
              ) : (
                <div className="state fail">
                  <h3>L’IA n’a pas répondu</h3>
                  <p>{ai.error}</p>
                  <button className="small ghost" onClick={() => setSettingsOpen(true)}>Ouvrir les réglages</button>
                </div>
              )}
            </div>
          </section>
        )}
      </main>

      {/* le copilote est un panneau, pas une colonne de lecture */}
      {copilotOpen && (
        <>
          <div className="scrim" onClick={() => setCopilotOpen(false)} />
          <aside className="panel" ref={copilotRef} aria-label="Copilote" id="copilot">
            <div className="panel-head">
              <h2>Copilote</h2>
              <button className="icon" aria-label="Fermer le copilote" onClick={() => setCopilotOpen(false)}>✕</button>
            </div>
            <p className="hint">Il connaît votre CV, votre dernière recherche et le nombre de candidatures de ce projet.</p>
            <div className="panel-body">
              {chat.length === 0 && (
                <div className="chips">
                  {['Quelles offres collent le mieux à mon CV ?', 'Pourquoi cette offre n’est pas recommandée ?', 'Combien de candidatures ai-je envoyées ?'].map((q) => (
                    <button key={q} className="chip" onClick={() => void sendChat(q)}>{q}</button>
                  ))}
                </div>
              )}
              {chat.map((m, i) => <p className="turn" data-role={m.role} key={i}>{rich(m.content)}</p>)}
            </div>
            <div className="panel-foot">
              <textarea ref={chatInputRef} id="chat" rows={3} value={chatDraft} onChange={(e) => setChatDraft(e.target.value)} placeholder="Une question sur votre recherche…" />
              <div className="row-actions">
                <button className="primary small" disabled={!chatDraft.trim()} onClick={() => void sendChat()}>Envoyer</button>
                <button className="ghost small" onClick={async () => { await api.chatReset(); setChat([]); }}>Nouvelle conversation</button>
              </div>
            </div>
          </aside>
        </>
      )}

      {settingsOpen && (
        <>
          <div className="scrim" onClick={() => setSettingsOpen(false)} />
          <section className="panel" ref={drawerRef} aria-label="Réglages">
            <div className="panel-head">
              <h2>Réglages</h2>
              <button className="icon" aria-label="Fermer les réglages" onClick={() => setSettingsOpen(false)}>✕</button>
            </div>
            <div className="field">
              <label htmlFor="p-name">Votre nom</label>
              <input id="p-name" value={profile?.fullName ?? ''} onChange={(e) => setProfile({ ...(profile ?? { fullName: '', email: '', phone: '', linkedinUrl: '', coverLetter: '' }), fullName: e.target.value })} />
            </div>
            <div className="field">
              <label htmlFor="p-email">Email</label>
              <input id="p-email" value={profile?.email ?? ''} onChange={(e) => setProfile({ ...(profile ?? { fullName: '', email: '', phone: '', linkedinUrl: '', coverLetter: '' }), email: e.target.value })} />
            </div>
            <div className="row-actions">
              <button className="small ghost" onClick={async () => { if (profile) { await api.profileSave(profile); } }}>Enregistrer</button>
            </div>

            <p className="eyebrow"><span className="num">Confort</span></p>
            <div className="seg" role="group" aria-label="Densité de l’interface">
              <button className="radio" aria-pressed={density === 'airy'} onClick={() => setDensity('airy')}>Aéré</button>
              <button className="radio" aria-pressed={density === 'compact'} onClick={() => setDensity('compact')}>Resserré</button>
            </div>

            <p className="eyebrow"><span className="num">IA</span></p>
            {providers.length > 0 && (
              <ul className="rowlist">
                {providers.map((p) => (
                  <li key={p.id}>
                    <b>{p.label}</b> · {p.model}<br />
                    <span className="meta">{p.baseUrl}</span>
                    <div className="row-actions">
                      <button className="small ghost" onClick={async () => { await api.providerSetActive(p.id); setActiveId(p.id); setHealth(await api.activeProviderHealth()); }}>Utiliser</button>
                      <button className="small ghost" onClick={async () => { setHealth(await api.providerHealth(p.id)); }}>Tester</button>
                      <button className="small danger" onClick={async () => { await api.providerRemove(p.id); setProviders(await api.providerList()); setHealth(await api.activeProviderHealth()); }}>Retirer</button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
            {health && (
              <p className="meta">
                {health.reachable ? ` joignable · ${health.models?.length ?? 0} modèle(s) disponible(s)` : ` pas joignable : ${health.error}`}
              </p>
            )}
            <div className="field">
              <label htmlFor="p-label">Nom de l’IA</label>
              <input id="p-label" value={newProvider.label} onChange={(e) => setNewProvider({ ...newProvider, label: e.target.value })} placeholder="Strata local" />
            </div>
            <div className="field">
              <label htmlFor="p-url">Adresse (base OpenAI-compatible)</label>
              <input id="p-url" value={newProvider.baseUrl} onChange={(e) => setNewProvider({ ...newProvider, baseUrl: e.target.value })} placeholder="http://localhost:8090/v1" aria-invalid={!isUrl(newProvider.baseUrl) && newProvider.baseUrl.length > 0} />
              {newProvider.baseUrl.length > 0 && !isUrl(newProvider.baseUrl) && (
                <p className="note" role="alert">L’adresse doit commencer par http:// ou https://</p>
              )}
            </div>
            <div className="field">
              <label htmlFor="p-model">Modèle</label>
              <input id="p-model" value={newProvider.model} onChange={(e) => setNewProvider({ ...newProvider, model: e.target.value })} placeholder="swift-iq2_xs" />
            </div>
            <div className="row-actions">
              <button className="small ghost" disabled={!isUrl(newProvider.baseUrl) || !newProvider.model.trim()} onClick={async () => {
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
