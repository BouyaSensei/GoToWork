import { useCallback, useEffect, useState } from 'react';
import type { JobPosting, JobSourceConfig, JobSourceKind, MatchScore, ParsedCV, SearchMode, SearchRun } from '@shared/types';
import { hashString } from '@shared/manualPostings';

const MODES: { id: SearchMode; label: string; desc: string }[] = [
  { id: 'basic', label: 'Basique', desc: 'Recommandations uniquement, aucune auto-candidature.' },
  { id: 'hybrid', label: 'Hybride', desc: 'Jusqu’au lien de candidature, avec votre validation.' },
  { id: 'total', label: 'Total', desc: 'Candidature automatique sur chaque offre éligible.' }
];

/** One-click sources verified to work (no API key). France Travail needs a
 *  free account: its button pre-fills the form instead of saving directly. */
const PRESETS: { label: string; url: string; kind: JobSourceKind }[] = [
  { label: 'RemoteOK', url: 'https://remoteok.com/api', kind: 'json' },
  { label: 'Remotive', url: 'https://remotive.com/api/remote-jobs?limit=100', kind: 'json' },
  { label: 'WeWorkRemotely (dev)', url: 'https://weworkremotely.com/categories/remote-programming-jobs.rss', kind: 'rss' },
  { label: 'France Travail (Pôle emploi)', url: '', kind: 'france-travail' }
];

function baseName(p: string): string {
  return p.split(/[\\/]/).pop() ?? p;
}

export default function JobSearch() {
  const [mode, setMode] = useState<SearchMode>('basic');
  const [query, setQuery] = useState('');
  const [country, setCountry] = useState('');
  const [region, setRegion] = useState('');
  const [blob, setBlob] = useState('');
  const [cv, setCv] = useState<ParsedCV | null>(null);
  const [sources, setSources] = useState<JobSourceConfig[]>([]);
  const [newLabel, setNewLabel] = useState('');
  const [newUrl, setNewUrl] = useState('');
  const [newKind, setNewKind] = useState<JobSourceKind>('rss');
  const [newClientId, setNewClientId] = useState('');
  const [newClientSecret, setNewClientSecret] = useState('');
  const [run, setRun] = useState<SearchRun | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  // The CV is project-wide: it is loaded once from the store on mount and
  // reused by every search until explicitly ejected.
  useEffect(() => {
    void window.gotowork.getCv().then(setCv);
    void window.gotowork.listSources().then(setSources);
  }, []);

  // Live status push from the main process.
  useEffect(() => {
    const off = window.gotowork.onSearchStatus((r) => setRun(r));
    return off;
  }, []);

  const loadCv = useCallback(async () => {
    const path = await window.gotowork.pickFile({
      title: 'Choisir votre CV',
      filters: [{ name: 'CV', extensions: ['pdf', 'docx', 'txt', 'md'] }]
    });
    if (!path) return;
    const parsed = await window.gotowork.parseCv({ filePath: path });
    await window.gotowork.saveCv({ cv: parsed }); // persist for the whole project
    setCv(parsed);
  }, []);

  const ejectCv = useCallback(async () => {
    await window.gotowork.clearCv();
    setCv(null);
  }, []);

  const addSource = useCallback(async () => {
    if (newKind === 'france-travail') {
      // France Travail: no URL — needs the OAuth2 client credentials only.
      if (!newClientId.trim() || !newClientSecret.trim()) {
        setError('France Travail : collez le client ID et le secret (compte gratuit sur francetravail.io).');
        return;
      }
      const label = newLabel.trim() || 'France Travail (Pôle emploi)';
      const source: JobSourceConfig = {
        id: `src_${hashString('ft_' + newClientId.trim())}`,
        label,
        url: '',
        kind: 'france-travail',
        clientId: newClientId.trim(),
        clientSecret: newClientSecret.trim()
      };
      setError(null);
      await window.gotowork.saveSource({ source });
      setSources(await window.gotowork.listSources());
      setNewLabel('');
      setNewClientId('');
      setNewClientSecret('');
      return;
    }
    const url = newUrl.trim();
    if (!/^https?:\/\/.+/i.test(url)) {
      setError('URL de flux invalide (http:// ou https://).');
      return;
    }
    setError(null);
    let label = newLabel.trim();
    if (!label) {
      try {
        label = new URL(url).hostname;
      } catch {
        label = newKind === 'json' ? 'API JSON' : 'Flux RSS';
      }
    }
    const source: JobSourceConfig = { id: `src_${hashString(url)}`, label, url, kind: newKind };
    await window.gotowork.saveSource({ source });
    setSources(await window.gotowork.listSources());
    setNewLabel('');
    setNewUrl('');
  }, [newLabel, newUrl, newKind, newClientId, newClientSecret]);

  const addPreset = useCallback(async (p: { label: string; url: string; kind: JobSourceKind }) => {
    setError(null);
    if (p.kind === 'france-travail') {
      // Needs credentials — pre-fill the form and let the user paste them.
      setNewKind('france-travail');
      setNewLabel(p.label);
      return;
    }
    const source: JobSourceConfig = { id: `src_${hashString(p.url)}`, label: p.label, url: p.url, kind: p.kind };
    await window.gotowork.saveSource({ source });
    setSources(await window.gotowork.listSources());
  }, []);

  const removeSource = useCallback(async (id: string) => {
    await window.gotowork.removeSource(id);
    setSources(await window.gotowork.listSources());
  }, []);

  const start = useCallback(async () => {
    if (!cv) {
      setError('Chargez d’abord votre CV (il sera conservé pour tout le projet).');
      return;
    }
    setBusy(true);
    setError(null);
    try {
      // The main process fetches every source (pasted blob + RSS feeds),
      // applies the geographic filter, scores against the persisted CV, and
      // drives the run per mode.
      const result = await window.gotowork.runSearch({
        mode,
        query: query || 'recherche',
        manualBlob: blob.trim() ? blob : undefined,
        location: {
          country: country.trim() || undefined,
          region: region.trim() || undefined
        }
      });
      setRun(result);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [cv, mode, query, blob, country, region]);

  return (
    <div>
      <header className="main-header">
        <h1>Recherche d’emploi</h1>
        <p>Matching seniorité-aware : un CV junior ne postule jamais à une offre senior.</p>
      </header>

      <div className="content">
        {/* ------------------------------ project CV ------------------ */}
        <div className="card">
          <div className="row spread">
            <div>
              <div className="card-title">CV du projet</div>
              {cv ? (
                <div className="card-hint" style={{ marginBottom: 0 }}>
                  <span className="mono">{baseName(cv.sourceFile)}</span>
                  {' · '}
                  {cv.title ?? 'Rôle non détecté'} · {cv.seniority}
                  {' — '}conservé pour toutes les recherches, jusqu’à éjection.
                </div>
              ) : (
                <div className="card-hint">Aucun CV enregistré. Il sera conservé pour tout le projet une fois inséré.</div>
              )}
            </div>
            <div className="row">
              <button className="btn" onClick={loadCv}>
                {cv ? 'Remplacer' : 'Choisir un CV'}
              </button>
              {cv && (
                <button className="btn" onClick={ejectCv}>
                  Ejecter
                </button>
              )}
            </div>
          </div>
        </div>

        {/* ------------------------------ sources --------------------- */}
        <div className="card">
          <div className="row spread">
            <div>
              <div className="card-title">Sources d’offres</div>
              <div className="card-hint">Flux RSS/Atom et API JSON interrogés à chaque recherche, en plus des offres collées ci-dessous.</div>
            </div>
          </div>

          <div className="row" style={{ marginBottom: 12, flexWrap: 'wrap', gap: 8 }}>
            <span className="muted" style={{ fontSize: 12.5 }}>Prêts à l’emploi :</span>
            {PRESETS.map((p) => {
              const added = p.kind === 'france-travail'
                ? sources.some((x) => x.kind === 'france-travail')
                : sources.some((x) => x.url === p.url);
              return (
                <button
                  key={p.url}
                  className="btn"
                  style={{ fontSize: 12.5, padding: '4px 10px' }}
                  disabled={added}
                  onClick={() => void addPreset(p)}
                >
                  {added ? `✓ ${p.label}` : `+ ${p.label}`}
                </button>
              );
            })}
          </div>

          {sources.length === 0 ? (
            <div className="hint" style={{ marginBottom: 12 }}>Aucun flux enregistré.</div>
          ) : (
            <div style={{ marginBottom: 12 }}>
              {sources.map((s) => (
                <div key={s.id} className="row spread" style={{ padding: '8px 0', borderBottom: '1px solid var(--line)' }}>
                  <div>
                    <span style={{ fontSize: 13.5 }}>{s.label}</span>{' '}
                    <span className="badge" style={{ fontSize: 10.5, verticalAlign: 'middle' }}>
                      {(s.kind ?? 'rss').toUpperCase()}
                    </span>{' '}
                    {s.url ? (
                      <span className="muted mono" style={{ fontSize: 12 }}>{s.url}</span>
                    ) : (
                      <span className="muted" style={{ fontSize: 12 }}>API officielle — identifiants enregistrés</span>
                    )}
                  </div>
                  <button className="btn" onClick={() => void removeSource(s.id)}>Retirer</button>
                </div>
              ))}
            </div>
          )}

          <div className="row" style={{ gap: 8, marginBottom: 8 }}>
            <select
              className="field"
              style={{ width: 170, flexShrink: 0 }}
              value={newKind}
              onChange={(e) => setNewKind(e.target.value as JobSourceKind)}
            >
              <option value="rss">Flux RSS/Atom</option>
              <option value="json">API JSON</option>
              <option value="france-travail">France Travail (FR)</option>
            </select>
            {newKind === 'france-travail' ? (
              <>
                <input
                  className="field"
                  style={{ flex: 1 }}
                  value={newClientId}
                  onChange={(e) => setNewClientId(e.target.value)}
                  placeholder="Client ID (francetravail.io)"
                />
                <input
                  className="field"
                  style={{ flex: 1 }}
                  type="password"
                  value={newClientSecret}
                  onChange={(e) => setNewClientSecret(e.target.value)}
                  placeholder="Client secret"
                />
              </>
            ) : (
              <input
                className="field"
                style={{ flex: 1 }}
                value={newUrl}
                onChange={(e) => setNewUrl(e.target.value)}
                placeholder={newKind === 'json' ? 'https://exemple.com/api-offres' : 'https://exemple.com/flux-offres.xml'}
              />
            )}
          </div>
          {newKind === 'france-travail' && (
            <div className="hint" style={{ marginBottom: 8 }}>
              Compte gratuit sur francetravail.io → créer une application (scope « api_offresdemploiv2 ») →
              copier le client ID et le secret. Toutes les offres d’emploi de France, en temps réel.
            </div>
          )}
          <div className="grid-2">
            <input
              className="field"
              value={newLabel}
              onChange={(e) => setNewLabel(e.target.value)}
              placeholder="Nom (optionnel)"
            />
            <button className="btn" onClick={() => void addSource()}>Ajouter</button>
          </div>
        </div>

        {/* ------------------------------ search ---------------------- */}
        <div className="card">
          <div className="card-title">Mode de recherche</div>
          <div className="card-hint">Choisissez jusqu’où l’outil va tout seul.</div>
          <div className="grid-3">
            {MODES.map((m) => (
              <button
                key={m.id}
                className={`btn ${mode === m.id ? 'primary' : ''}`}
                style={{ textAlign: 'left', padding: 14 }}
                onClick={() => setMode(m.id)}
              >
                <div style={{ fontWeight: 600 }}>{m.label}</div>
                <div className="muted" style={{ fontSize: 12, marginTop: 4 }}>{m.desc}</div>
              </button>
            ))}
          </div>

          <label className="lbl">Requête (poste, ville, mots-clés)</label>
          <input className="field" value={query} onChange={(e) => setQuery(e.target.value)} placeholder="ex: développeur frontend React, Paris, remote" />

          <div className="grid-2" style={{ marginTop: 12 }}>
            <div>
              <label className="lbl">Pays (optionnel)</label>
              <input className="field" value={country} onChange={(e) => setCountry(e.target.value)} placeholder="ex: France, Germany, USA" />
            </div>
            <div>
              <label className="lbl">Région / ville (optionnel)</label>
              <input className="field" value={region} onChange={(e) => setRegion(e.target.value)} placeholder="ex: Paris, Berlin, Remote" />
            </div>
          </div>

          <label className="lbl">Offres collées (format : Titre | Société | Lieu | URL, une par bloc)</label>
          <textarea
            className="field"
            value={blob}
            onChange={(e) => setBlob(e.target.value)}
            placeholder={'Senior Frontend Dev | Acme Corp | Paris | https://…\nReact, TypeScript, 5 ans d’expérience…\n\nJunior Backend | StartupX | Remote | https://…\nPython, FastAPI…'}
            style={{ minHeight: 100 }}
          />

          <div className="row mt">
            <button className="btn primary" onClick={start} disabled={busy}>
              {busy ? 'Lancement…' : `Lancer la recherche (${MODES.find((m) => m.id === mode)?.label})`}
            </button>
          </div>

          {error && <div className="badge bad mt">{error}</div>}
        </div>

        {run && <RunPanel run={run} country={country} region={region} />}
      </div>
    </div>
  );
}

function RunPanel({ run, country, region }: { run: SearchRun; country: string; region: string }) {
  const statusLabel: Record<SearchRun['status'], string> = {
    idle: 'En attente',
    searching: 'Recherche…',
    'awaiting-approval': 'En attente de validation',
    applying: 'Candidature en cours…',
    done: 'Terminé',
    error: 'Erreur'
  };

  const jobsById = new Map(run.jobs.map((j) => [j.id, j]));

  // Live geographic filter on the displayed list — lets the user narrow the
  // results without re-running the search (the server already applied it at
  // search time, so auto-apply was never targeting a job outside the area).
  const c = country.trim().toLowerCase();
  const r = region.trim().toLowerCase();
  const filterActive = !!(c || r);
  const visibleResults = !filterActive
    ? run.results
    : run.results.filter((m) => {
        const j = jobsById.get(m.jobId);
        if (!j) return false;
        const hay = `${j.location}\n${j.company}\n${j.description}`.toLowerCase();
        if (c && !hay.includes(c)) return false;
        if (r && !hay.includes(r)) return false;
        return true;
      });

  return (
    <div className="card">
      <div className="row spread" style={{ marginBottom: 14 }}>
        <div>
          <div className="card-title">Résultats</div>
          <div className="card-hint">
            {filterActive && visibleResults.length !== run.results.length
              ? `${visibleResults.length}/${run.results.length} offre(s) (filtre géographique) · `
              : `${run.results.length} offre(s) · `}
            {run.appliedJobIds.length} candidature(s)
          </div>
        </div>
        <span className={`badge ${run.status === 'done' ? 'ok' : run.status === 'error' ? 'bad' : 'warn'}`}>
          {statusLabel[run.status]}
        </span>
      </div>

      {run.status === 'awaiting-approval' && run.pendingApproval && (
        <div className="card" style={{ borderColor: 'var(--accent-dim)', background: 'var(--accent-soft)', marginBottom: 16 }}>
          <div className="card-title">Validation requise (mode hybride)</div>
          <div className="card-hint" style={{ marginBottom: 12 }}>
            Candidater à « {run.pendingApproval.title} » chez {run.pendingApproval.company} ?
          </div>
          <div className="row">
            <button
              className="btn primary"
              onClick={() =>
                window.gotowork.respondApproval(run.id, run.pendingApproval!.jobId, true)
              }
            >
              Candidater
            </button>
            <button
              className="btn"
              onClick={() =>
                window.gotowork.respondApproval(run.id, run.pendingApproval!.jobId, false)
              }
            >
              Passer
            </button>
          </div>
        </div>
      )}

      {visibleResults.length === 0 ? (
        <div className="empty">
          {run.results.length > 0 && filterActive
            ? 'Aucune offre ne correspond au filtre géographique — élargissez pays/région ou relancez la recherche.'
            : 'Aucune offre trouvée. Ajoutez un flux RSS ou collez des offres ci-dessus, puis relancez.'}
        </div>
      ) : (
        visibleResults.map((m) => <JobResult key={m.jobId} match={m} job={jobsById.get(m.jobId)} />)
      )}

      {run.log.length > 0 && (
        <>
          <div className="divider" />
          <div className="card-hint" style={{ marginBottom: 8 }}>Journal</div>
          <div className="log">
            {run.log.map((l, i) => (
              <div key={i} className={`log-line ${l.level}`}>
                <span className="ts">{new Date(l.ts).toLocaleTimeString('fr-FR')}</span>
                <span className="msg">{l.message}</span>
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}

function JobResult({ match, job }: { match: MatchScore; job?: JobPosting }) {
  const scorePct = (match.score * 100).toFixed(0);
  const hasUrl = !!job?.url && /^https?:\/\//i.test(job.url);
  return (
    <div className="job-card">
      <div className="job-head">
        <div>
          <div className="job-title">{job?.title ?? `Offre #${match.jobId.slice(-4)}`}</div>
          <div className="job-co">
            {job ? `${job.company} · ${job.location}` : '—'}
            {' · '}Fit : {scorePct}% · seniorité effective {match.seniorityFit}
          </div>
        </div>
        <span className={`badge ${match.eligibleForAutoApply ? 'ok' : 'warn'}`}>
          {match.eligibleForAutoApply ? 'Éligible auto-candidature' : 'Non éligible'}
        </span>
      </div>

      {(job?.remote || match.skillMatches.length > 0 || match.skillGaps.length > 0) && (
        <div className="job-meta">
          {job?.remote && <span className="badge">Remote</span>}
          {match.skillMatches.slice(0, 8).map((s) => (
            <span key={s} className="badge ok">{s}</span>
          ))}
          {match.skillGaps.slice(0, 4).map((s) => (
            <span key={s} className="badge bad">{s}</span>
          ))}
        </div>
      )}

      {match.reasons.length > 0 && (
        <ul className="job-reasons">
          {match.reasons.map((r, i) => (
            <li key={i}>{r}</li>
          ))}
        </ul>
      )}

      {hasUrl && (
        <div className="row mt" style={{ marginTop: 12 }}>
          <button className="btn" onClick={() => window.gotowork.openExternal({ url: job!.url })}>
            Ouvrir l’offre
          </button>
        </div>
      )}
    </div>
  );
}
