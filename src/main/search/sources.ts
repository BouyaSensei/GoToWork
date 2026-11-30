/**
 * Job-source abstraction.
 *
 * A `JobSource` yields candidate `JobPosting`s for a query. We ship one source
 * that always works — the manual source, where the user pastes postings (or a
 * block of them) and we parse them into structured records. Remote sources
 * (RSS feeds, public APIs, or a browser-automation bridge) plug in behind the
 * same interface so they can be added without touching the matcher or UI.
 *
 * We deliberately do NOT ship a scraper for Indeed/LinkedIn: those sites are
 * bot-walled and scraping them violates their ToS. The manual source + optional
 * user-supplied RSS/API sources is the honest, durable design. A browser bridge
 * (the app can drive the user's own logged-in session) is the sanctioned path
 * for "apply on my behalf" in total mode.
 */

import type { JobPosting } from '../../shared/types';
import { detectRequiredSeniority, hashString, parseManualPostings } from '../../shared/manualPostings';

export interface JobSource {
  readonly id: string;
  readonly label: string;
  /** Fetch postings matching a free-text query. */
  search(query: string): Promise<JobPosting[]>;
}

/* ----------------------------- manual source ----------------------- */

/** A JobSource backed by a user-pasted blob. */
export class ManualJobSource implements JobSource {
  readonly id = 'manual';
  readonly label = 'Manual / pasted postings';
  constructor(private readonly blob: string) {}
  async search(_query?: string): Promise<JobPosting[]> {
    return parseManualPostings(this.blob);
  }
}

/* ----------------------------- RSS source -------------------------- */

/** A minimal RSS/Atom job-feed source for sites that expose a public feed.
 *  Parses <item><title>/<link>/<description> into postings. No auth required
 *  for public feeds; user supplies the feed URL. */
export class RssJobSource implements JobSource {
  readonly id: string;
  readonly label: string;
  private readonly fetchImpl: typeof fetch;

  constructor(
    private readonly feedUrl: string,
    label?: string,
    fetchImpl: typeof fetch = globalThis.fetch.bind(globalThis)
  ) {
    this.id = `rss_${hashString(feedUrl)}`;
    this.label = label ?? 'RSS feed';
    this.fetchImpl = fetchImpl;
  }

  async search(_query?: string): Promise<JobPosting[]> {
    const res = await this.fetchImpl(this.feedUrl);
    if (!res.ok) throw new Error(`Feed request failed: HTTP ${res.status}`);
    const xml = await res.text();
    return parseRss(xml, this.label);
  }
}

/* ----------------------------- JSON API source --------------------- */

/** A JobSource backed by a public JSON jobs API (no auth required).
 *  Auto-detects the response shape:
 *    - top-level array   → RemoteOK style ({ position, company, location, ... })
 *    - { "jobs": [...] } → Remotive style ({ title, company_name, ... }) */
export class JsonApiJobSource implements JobSource {
  readonly id: string;
  readonly label: string;
  private readonly fetchImpl: typeof fetch;

  constructor(
    private readonly apiUrl: string,
    label?: string,
    fetchImpl: typeof fetch = globalThis.fetch.bind(globalThis)
  ) {
    this.id = `json_${hashString(apiUrl)}`;
    this.label = label ?? 'JSON API';
    this.fetchImpl = fetchImpl;
  }

  async search(_query?: string): Promise<JobPosting[]> {
    const res = await this.fetchImpl(this.apiUrl);
    if (!res.ok) throw new Error(`API request failed: HTTP ${res.status}`);
    return parseJobJson(await res.text(), this.label);
  }
}

export function parseJobJson(text: string, sourceLabel: string): JobPosting[] {
  let data: unknown;
  try {
    data = JSON.parse(text);
  } catch {
    throw new Error('Réponse non-JSON de l’API d’offres.');
  }
  // RemoteOK returns a bare array; Remotive wraps it in { jobs: [...] }.
  const arr: unknown = Array.isArray(data) ? data : (data as { jobs?: unknown }).jobs;
  if (!Array.isArray(arr)) throw new Error('Format de réponse inconnu (ni tableau, ni { jobs: [...] }).');
  const items = arr.map((raw) => raw as Record<string, unknown>);
  // Drop stub entries with neither a title nor a URL (RemoteOK returns a few).
  return items
    .filter((raw) => pick(raw.position, raw.title) || str(raw.url))
    .map((raw, i) => jsonItemToPosting(raw, i, sourceLabel));
}

function str(v: unknown): string {
  return typeof v === 'string' ? v.trim() : '';
}

/** First non-empty string among the candidates (APIs differ in field names). */
function pick(...vals: unknown[]): string {
  for (const v of vals) {
    const s = str(v);
    if (s) return s;
  }
  return '';
}

function jsonItemToPosting(raw: Record<string, unknown>, i: number, sourceLabel: string): JobPosting {
  // RemoteOK: position/company/location/description ·
  // Remotive: title/company_name/candidate_required_location/job_description.
  // Real feeds contain stub items with missing fields — fall back gracefully.
  const title = pick(raw.position, raw.title) || `Offre ${i + 1}`;
  const company = pick(raw.company, raw.company_name) || 'Unknown';
  const location = pick(raw.location, raw.candidate_required_location) || '—';
  const description = stripHtml(pick(raw.description, raw.job_description));
  const url = str(raw.url) || '#';
  const salary = str(raw.salary) || undefined;
  return {
    id: `json_${i}_${hashString(url + title)}`,
    title,
    company,
    location,
    remote: /remote|télétravail|worldwide|anywhere/i.test(`${location} ${description}`),
    requiredSeniority: detectRequiredSeniority(`${title}\n${description}`),
    url,
    source: sourceLabel,
    description,
    salary,
    postedAt: new Date().toISOString()
  };
}

/* --------------------- France Travail (Pôle emploi) source ----------- */

/** The official France Travail job-offer API — the only operational source of
 *  French postings (APEC/Indeed/WTTJ expose no public feed). Auth is OAuth2
 *  client-credentials with a free account from francetravail.io.
 *
 *  Flow: POST client_id/client_secret → access_token, then
 *        GET /v2/offres/search?motsCles=<query>&range=1-150 (Bearer). */
export const FT_TOKEN_URL =
  'https://entreprise.francetravail.fr/connexion/oauth2/access_token?realm=/partenaire';
export const FT_SEARCH_URL =
  'https://api.francetravail.io/partenaire/offresdemploi/v2/offres/search';

interface FtLieu {
  libelle?: string;
  codePostal?: string;
}
interface FtEntreprise {
  nom?: string;
}
interface FtContact {
  urlPostulation?: string;
  urlRecruteur?: string;
}
interface FtOffre {
  id?: string;
  intitule?: string;
  description?: string;
  typeContratLibelle?: string;
  dureeTravailLibelleConverti?: string;
  conditionExercice?: string;
  lieuTravail?: FtLieu;
  entreprise?: FtEntreprise;
  contact?: FtContact;
  competences?: { nomComp?: string }[];
}

export class FranceTravailJobSource implements JobSource {
  readonly id: string;
  readonly label: string;
  private readonly fetchImpl: typeof fetch;

  constructor(
    private readonly clientId: string,
    private readonly clientSecret: string,
    label?: string,
    fetchImpl: typeof fetch = globalThis.fetch.bind(globalThis)
  ) {
    this.id = `ft_${hashString(clientId)}`;
    this.label = label ?? 'France Travail';
    this.fetchImpl = fetchImpl;
  }

  async search(query?: string): Promise<JobPosting[]> {
    const token = await this.fetchToken();
    const params = new URLSearchParams();
    const q = query?.trim();
    if (q) params.set('motsCles', q);
    params.set('range', '1-150'); // max page size per the API spec
    const res = await this.fetchImpl(`${FT_SEARCH_URL}?${params.toString()}`, {
      headers: { authorization: `Bearer ${token}` },
      signal: AbortSignal.timeout(30_000)
    });
    if (!res.ok) throw new Error(`France Travail a répondu HTTP ${res.status} — vérifiez les identifiants.`);
    const data = (await res.json()) as { resultats?: FtOffre[] };
    return parseFranceTravail(data.resultats ?? [], this.label);
  }

  private async fetchToken(): Promise<string> {
    if (!this.clientId || !this.clientSecret) {
      throw new Error('France Travail : client ID et secret manquants (compte gratuit sur francetravail.io).');
    }
    const body = new URLSearchParams({
      grant_type: 'client_credentials',
      client_id: this.clientId,
      client_secret: this.clientSecret,
      scope: 'api_offresdemploiv2'
    });
    const res = await this.fetchImpl(FT_TOKEN_URL, {
      method: 'POST',
      headers: { 'content-type': 'application/x-www-form-urlencoded' },
      body,
      signal: AbortSignal.timeout(30_000)
    });
    if (!res.ok) {
      throw new Error(`Authentification France Travail échouée (HTTP ${res.status}) — vérifiez le client ID et le secret.`);
    }
    const data = (await res.json()) as { access_token?: string };
    if (!data.access_token) throw new Error('Réponse d’authentification France Travail sans access_token.');
    return data.access_token;
  }
}

/** Map a France Travail /v2/offres/search payload to JobPostings. */
export function parseFranceTravail(offres: FtOffre[], sourceLabel: string): JobPosting[] {
  return offres
    .filter((o) => typeof o.intitule === 'string' && o.intitule.trim())
    .map((o, i) => ftToPosting(o, i, sourceLabel));
}

function ftToPosting(o: FtOffre, i: number, sourceLabel: string): JobPosting {
  const id = str(o.id) || `ft_${i}`;
  const title = (str(o.intitule) || `Offre ${i + 1}`).trim();
  const company = str(o.entreprise?.nom) || 'Unknown';
  const lieu = o.lieuTravail ?? {};
  const location = [str(lieu.libelle), str(lieu.codePostal)].filter(Boolean).join(' ') || 'France';
  // competences join into the description so the matcher can score them.
  const skills = (o.competences ?? []).map((c) => str(c.nomComp)).filter(Boolean);
  const description = [
    str(o.description),
    o.typeContratLibelle ? `Contrat : ${str(o.typeContratLibelle)}` : '',
    o.dureeTravailLibelleConverti ? str(o.dureeTravailLibelleConverti) : '',
    skills.length ? `Compétences : ${skills.join(', ')}` : ''
  ]
    .filter(Boolean)
    .join('\n');
  const url =
    str(o.contact?.urlPostulation) ||
    str(o.contact?.urlRecruteur) ||
    `https://candidat.francetravail.fr/offres/recherche/detail/${encodeURIComponent(id)}`;
  return {
    id: `ft_${hashString(url + title)}`,
    title,
    company,
    location,
    remote: /télétravail|teletravail|full remote|100 ?% remote/i.test(`${location}\n${description}`),
    requiredSeniority: detectRequiredSeniority(`${title}\n${description}`),
    url,
    source: sourceLabel,
    description,
    postedAt: new Date().toISOString()
  };
}

export function parseRss(xml: string, sourceLabel: string): JobPosting[] {
  const items = [...xml.matchAll(/<item[\s>][\s\S]*?<\/item>/g)].map((m) => m[0]);
  if (items.length === 0) {
    // Atom fallback.
    return [...xml.matchAll(/<entry[\s>][\s\S]*?<\/entry>/g)]
      .map((m) => m[0])
      .map((entry, i) => atomToPosting(entry, i, sourceLabel));
  }
  return items.map((item, i) => rssItemToPosting(item, i, sourceLabel));
}

function field(xml: string, tag: string): string {
  const m = xml.match(new RegExp(`<${tag}[^>]*>([\\s\\S]*?)</${tag}>`));
  if (!m) return '';
  // Unwrap CDATA sections first — some feeds (e.g. hnrss.org) wrap titles and
  // descriptions in CDATA, and the HTML tag stripper would eat the whole block
  // since a CDATA section contains no '>' until its closing marker.
  const noCdata = m[1].replace(/<!\[CDATA\[([\s\S]*?)\]\]>/g, '$1');
  return decodeEntities(noCdata.trim());
}

function rssItemToPosting(item: string, i: number, sourceLabel: string): JobPosting {
  const title = field(item, 'title') || `Posting ${i + 1}`;
  const link = field(item, 'link');
  const description = stripHtml(field(item, 'description'));
  return toPosting(title, link, description, i, sourceLabel, guessCompanyFromTitle(title));
}

function atomToPosting(entry: string, i: number, sourceLabel: string): JobPosting {
  const title = field(entry, 'title') || `Posting ${i + 1}`;
  const linkMatch = entry.match(/<link[^>]*href="([^"]+)"/);
  const summary = stripHtml(field(entry, 'summary') || field(entry, 'content'));
  return toPosting(title, linkMatch?.[1] ?? '#', summary, i, sourceLabel, guessCompanyFromTitle(title));
}

/** Many job feeds (WeWorkRemotely & co) use "Company: Role" titles — recover
 *  the company from that convention. */
function guessCompanyFromTitle(title: string): string {
  const colon = title.indexOf(': ');
  if (colon > 0 && colon <= 40) return title.slice(0, colon).trim();
  return 'Unknown';
}

function toPosting(
  title: string,
  url: string,
  description: string,
  i: number,
  sourceLabel: string,
  company = 'Unknown'
): JobPosting {
  return {
    id: `rss_${i}_${hashString(url + title)}`,
    title,
    company,
    location: '—',
    remote: /remote|télétravail/i.test(description),
    requiredSeniority: detectRequiredSeniority(`${title}\n${description}`),
    url,
    source: sourceLabel,
    description,
    postedAt: new Date().toISOString()
  };
}

function stripHtml(s: string): string {
  // CDATA is already unwrapped by field(); drop remaining HTML tags.
  return s.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();
}

function decodeEntities(s: string): string {
  return s
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;|&apos;/g, "'");
}
