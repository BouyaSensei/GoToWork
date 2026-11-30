import { test } from 'node:test';
import assert from 'node:assert/strict';
import {
  FranceTravailJobSource,
  JsonApiJobSource,
  ManualJobSource,
  RssJobSource,
  parseFranceTravail,
  parseJobJson,
  parseRss
} from '../src/main/search/sources';
import type { JobPosting } from '../src/shared/types';

const RSS_XML = `<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0">
  <channel>
    <title>Offres</title>
    <item>
      <title>Frontend Developer</title>
      <link>https://jobs.example.com/frontend-dev</link>
      <description>React, TypeScript. Remote friendly.</description>
    </item>
    <item>
      <title>Senior Backend Engineer</title>
      <link>https://jobs.example.com/backend</link>
      <description><![CDATA[Python &amp; PostgreSQL, on-site in Paris.]]></description>
    </item>
  </channel>
</rss>`;

const ATOM_XML = `<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Jobs</title>
  <entry>
    <title>Data Engineer</title>
    <link href="https://jobs.example.com/data"/>
    <summary>Kafka, Python. Télétravail possible.</summary>
  </entry>
</feed>`;

test('parseRss parses RSS 2.0 items into postings', () => {
  const jobs = parseRss(RSS_XML, 'Test feed');
  assert.equal(jobs.length, 2);

  const [a, b] = jobs;
  assert.equal(a.title, 'Frontend Developer');
  assert.equal(a.url, 'https://jobs.example.com/frontend-dev');
  assert.match(a.description, /React/);
  assert.equal(a.remote, true); // "Remote friendly"
  assert.equal(a.source, 'Test feed');
  assert.equal(a.requiredSeniority, 'mid');

  assert.equal(b.title, 'Senior Backend Engineer');
  assert.equal(b.requiredSeniority, 'senior');
  assert.equal(b.remote, false);
  // Entities decoded.
  assert.match(b.description, /Python & PostgreSQL/);
});

test('parseRss falls back to Atom entries', () => {
  const jobs = parseRss(ATOM_XML, 'Atom feed');
  assert.equal(jobs.length, 1);
  assert.equal(jobs[0].title, 'Data Engineer');
  assert.equal(jobs[0].url, 'https://jobs.example.com/data');
  assert.equal(jobs[0].remote, true); // "Télétravail"
});

test('parseRss recovers the company from "Company: Role" titles (WeWorkRemotely style)', () => {
  const xml = `<?xml version="1.0"?>
<rss version="2.0"><channel><title>Jobs</title>
<item><title>Acme Corp: Frontend Engineer</title><link>https://acme.example/fe</link><description>React.</description></item>
<item><title>Plain Title Without Company</title><link>https://x.example/j</link><description>Vue.</description></item>
</channel></rss>`;
  const jobs = parseRss(xml, 'WWR');
  assert.equal(jobs[0].company, 'Acme Corp');
  assert.equal(jobs[1].company, 'Unknown');
});

test('parseRss unwraps CDATA-wrapped titles (hnrss.org style)', () => {
  const xml = `<?xml version="1.0"?>
<rss version="2.0"><channel><title>HN</title>
<item><title><![CDATA[Who is hiring? (July 2026)]]></title><link>https://news.ycombinator.com/item?id=123</link><description><![CDATA[Monthly thread. <b>Remote</b> roles welcome.]]></description></item>
</channel></rss>`;
  const jobs = parseRss(xml, 'HN');
  assert.equal(jobs.length, 1);
  assert.equal(jobs[0].title, 'Who is hiring? (July 2026)');
  assert.match(jobs[0].description, /Monthly thread\. Remote roles welcome\./);
  assert.equal(jobs[0].remote, true);
});

test('RssJobSource.search fetches the feed and parses it', async () => {
  const fakeFetch: typeof fetch = async (input) => {
    assert.equal(String(input), 'https://example.com/feed.xml');
    return new Response(RSS_XML, { status: 200 });
  };
  const source = new RssJobSource('https://example.com/feed.xml', 'Example', fakeFetch);
  const jobs = await source.search('frontend');
  assert.equal(jobs.length, 2);
  assert.ok(jobs.every((j) => j.source === 'Example'));
});

test('RssJobSource.search throws on a non-OK response', async () => {
  const fakeFetch: typeof fetch = async () => new Response('nope', { status: 503 });
  const source = new RssJobSource('https://example.com/feed.xml', 'Example', fakeFetch);
  await assert.rejects(() => source.search('x'), /HTTP 503/);
});

test('ManualJobSource.search parses the pasted blob', async () => {
  const blob = [
    'Frontend Dev | Acme | Paris | https://acme.example/job1',
    'React, TypeScript, 5 ans d’expérience.',
    '',
    'Junior Backend | StartupX | Remote | https://sx.example/job2',
    'Python, FastAPI.'
  ].join('\n');
  const source = new ManualJobSource(blob);
  const jobs: JobPosting[] = await source.search('frontend');
  assert.equal(jobs.length, 2);
  assert.equal(jobs[0].title, 'Frontend Dev');
  assert.equal(jobs[0].company, 'Acme');
  assert.equal(jobs[0].url, 'https://acme.example/job1');
  assert.equal(jobs[1].remote, true);
  assert.equal(jobs[1].requiredSeniority, 'junior');
});

/* ------------------------------ JSON sources ----------------------- */

// Trimmed samples of the real API payloads (fetched live).
const REMOTEOK_SAMPLE = JSON.stringify([
  { tags: [], description: '' }, // stub item present in the real feed
  {
    id: '1137531',
    position: 'Associate Data Scientist',
    company: 'AlgaeCal',
    location: 'Vancouver',
    url: 'https://remoteOK.com/remote-jobs/remote-associate-data-scientist-algaecal-1137531',
    tags: ['python', 'dev'],
    description: '<p>Machine Learning Maestro: you work with data. <b>Remote</b> friendly.</p>'
  }
]);

const REMOTIVE_SAMPLE = JSON.stringify({
  jobs: [
    {
      id: 2069746,
      title: 'Tech Lead Full-Stack Rails Engineer',
      company_name: 'Mitre Media',
      candidate_required_location: 'USA, Canada, USA timezones',
      job_type: 'full_time',
      category: 'Software Development',
      url: 'https://remotive.com/remote-jobs/software-development/tech-lead-full-stack-rails-engineer-2069746',
      tags: ['api', 'docker'],
      salary: '$170k - $200k',
      job_description: '<p>Lead a team of engineers.</p>'
    },
    {
      id: 1680495,
      title: 'Remote Office Assistant',
      company_name: 'Coalition Technologies',
      candidate_required_location: 'Worldwide',
      url: 'https://remotive.com/remote-jobs/marketing/remote-office-assistant-1680495',
      salary: '$35k - $52k'
    }
  ]
});

test('parseJobJson maps RemoteOK-style bare arrays and drops stub items', () => {
  const jobs = parseJobJson(REMOTEOK_SAMPLE, 'RemoteOK');
  assert.equal(jobs.length, 1); // the stub item (no position/company) is dropped

  const [real] = jobs;
  assert.equal(real.title, 'Associate Data Scientist');
  assert.equal(real.company, 'AlgaeCal');
  assert.equal(real.location, 'Vancouver');
  assert.match(real.url, /remoteOK\.com/);
  assert.equal(real.remote, true); // "Remote friendly" in description
  assert.match(real.description, /Machine Learning Maestro/);
  assert.ok(!real.description.includes('<p>')); // HTML stripped
});

test('parseJobJson maps Remotive-style { jobs } payloads', () => {
  const jobs = parseJobJson(REMOTIVE_SAMPLE, 'Remotive');
  assert.equal(jobs.length, 2);

  const [lead, office] = jobs;
  assert.equal(lead.title, 'Tech Lead Full-Stack Rails Engineer');
  assert.equal(lead.company, 'Mitre Media');
  assert.equal(lead.location, 'USA, Canada, USA timezones');
  assert.equal(lead.salary, '$170k - $200k');
  assert.equal(lead.requiredSeniority, 'lead');

  assert.equal(office.remote, true); // "Worldwide"
  assert.equal(office.salary, '$35k - $52k');
});

test('parseJobJson throws on non-JSON and unknown shapes', () => {
  assert.throws(() => parseJobJson('<html>nope</html>', 'X'), /non-JSON/);
  assert.throws(() => parseJobJson(JSON.stringify({ foo: 1 }), 'X'), /inconnu/);
});

test('JsonApiJobSource.search fetches the API and maps it', async () => {
  const fakeFetch: typeof fetch = async (input) => {
    assert.equal(String(input), 'https://remoteok.com/api');
    return new Response(REMOTEOK_SAMPLE, { status: 200 });
  };
  const source = new JsonApiJobSource('https://remoteok.com/api', 'RemoteOK', fakeFetch);
  const jobs = await source.search('data');
  assert.equal(jobs.length, 1); // stub dropped
  assert.ok(jobs.every((j) => j.source === 'RemoteOK'));
});

test('JsonApiJobSource.search throws on a non-OK response', async () => {
  const fakeFetch: typeof fetch = async () => new Response('nope', { status: 500 });
  const source = new JsonApiJobSource('https://example.com/api', 'X', fakeFetch);
  await assert.rejects(() => source.search('x'), /HTTP 500/);
});

/* --------------------------- France Travail source ------------------ */

// Trimmed sample of the real /v2/offres/search payload (shape from the
// official OpenAPI spec: api.francetravail.io/partenaire/offresdemploi).
const FT_SAMPLE = JSON.stringify({
  resultats: [
    {
      id: '209WHZN',
      intitule: 'Développeur Frontend React (H/F)',
      description: 'Conception et développement d’interfaces. Télétravail 3 jours/semaine.',
      typeContratLibelle: 'CDI',
      dureeTravailLibelleConverti: 'Temps plein',
      lieuTravail: { libelle: 'Paris', codePostal: '75001' },
      entreprise: { nom: 'ACME SAS' },
      contact: { urlPostulation: 'https://recrutement.acme.example/postuler/209WHZN' },
      competences: [{ nomComp: 'React' }, { nomComp: 'TypeScript' }]
    },
    {
      id: '201FXSR',
      intitule: 'Ingénieur Maintenance (H/F)',
      description: 'Maintenance du réseau ferré national.',
      typeContratLibelle: 'CDI',
      lieuTravail: { libelle: 'Lyon', codePostal: '69000' },
      entreprise: { nom: 'SNCF' }
    },
    { intitule: '' } // stub without title — must be dropped
  ]
});

test('parseFranceTravail maps offers and drops title-less stubs', () => {
  const jobs = parseFranceTravail(JSON.parse(FT_SAMPLE).resultats, 'France Travail');
  assert.equal(jobs.length, 2);

  const [fe, maint] = jobs;
  assert.equal(fe.title, 'Développeur Frontend React (H/F)');
  assert.equal(fe.company, 'ACME SAS');
  assert.equal(fe.location, 'Paris 75001');
  assert.equal(fe.remote, true); // "Télétravail" in description
  assert.equal(fe.url, 'https://recrutement.acme.example/postuler/209WHZN');
  assert.match(fe.description, /Contrat : CDI/);
  assert.match(fe.description, /Compétences : React, TypeScript/);

  // No contact → falls back to the public offer page on candidat.francetravail.fr.
  assert.equal(maint.url, 'https://candidat.francetravail.fr/offres/recherche/detail/201FXSR');
  assert.equal(maint.remote, false);
});

test('FranceTravailJobSource.search authenticates then queries with Bearer + motsCles', async () => {
  const calls: { url: string; init?: RequestInit }[] = [];
  const fakeFetch: typeof fetch = async (input, init) => {
    calls.push({ url: String(input), init });
    if (String(input).includes('access_token')) {
      return new Response(JSON.stringify({ access_token: 'tok-123', token_type: 'Bearer' }), { status: 200 });
    }
    return new Response(FT_SAMPLE, { status: 200 });
  };
  const source = new FranceTravailJobSource('client-id', 'secret', 'France Travail', fakeFetch);
  const jobs = await source.search('développeur frontend');

  assert.equal(jobs.length, 2);
  assert.equal(calls.length, 2);
  // 1) token request: POST, form-encoded client credentials.
  assert.equal(calls[0].init?.method, 'POST');
  assert.match(String(calls[0].init?.body), /grant_type=client_credentials/);
  assert.match(String(calls[0].init?.body), /client_id=client-id/);
  // 2) search request: Bearer token + motsCles + range.
  assert.match(calls[1].url, /api\.francetravail\.io\/partenaire\/offresdemploi\/v2\/offres\/search/);
  assert.match(calls[1].url, /motsCles=d%C3%A9veloppeur\+frontend/);
  assert.match(calls[1].url, /range=1-150/);
  assert.equal((calls[1].init?.headers as Record<string, string>)['authorization'], 'Bearer tok-123');
});

test('FranceTravailJobSource.search rejects when credentials are missing', async () => {
  const source = new FranceTravailJobSource('', '', 'X');
  await assert.rejects(() => source.search('x'), /client ID et secret manquants/);
});

test('FranceTravailJobSource.search surfaces auth failures', async () => {
  const fakeFetch: typeof fetch = async (input) =>
    String(input).includes('access_token')
      ? new Response('invalid client', { status: 401 })
      : new Response('{}', { status: 200 });
  const source = new FranceTravailJobSource('bad', 'creds', 'X', fakeFetch);
  await assert.rejects(() => source.search('x'), /Authentification France Travail échouée \(HTTP 401\)/);
});
