import { test } from 'node:test';
import assert from 'node:assert/strict';
import os from 'node:os';
import path from 'node:path';
import fs from 'node:fs/promises';
import http from 'node:http';
import { AppService } from '../src/main/service';
import type { ProviderConfig, SearchRun } from '../src/shared/types';

async function makeService(): Promise<AppService> {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
  const service = new AppService({ userDataDir: dir });
  await service.init();
  return service;
}

function provider(over: Partial<ProviderConfig> = {}): ProviderConfig {
  return {
    id: 'p1',
    kind: 'ollama',
    label: 'Ollama (test)',
    baseUrl: 'http://127.0.0.1:9/v1', // port 9 (discard): nothing listens there
    model: 'test-model',
    enabled: true,
    ...over
  };
}

test('activeProviderHealth returns null when no provider is configured', async () => {
  const service = await makeService();
  assert.equal(await service.activeProviderHealth(), null);
});

test('activeProviderHealth returns null when the active provider is disabled', async () => {
  const service = await makeService();
  await service.saveProvider(provider({ enabled: false }));
  assert.equal(await service.activeProviderHealth(), null);
});

test('activeProviderHealth reports unreachable for a dead endpoint', async () => {
  const service = await makeService();
  await service.saveProvider(provider());
  const health = await service.activeProviderHealth();
  assert.ok(health, 'expected a health report, not null');
  assert.equal(health!.reachable, false);
});

test('providerHealth reports unreachable when the provider is disabled', async () => {
  const service = await makeService();
  await service.saveProvider(provider({ enabled: false }));
  const health = await service.providerHealth('p1');
  assert.equal(health.reachable, false);
  assert.equal(health.error, 'Provider désactivé');
});

function cvWith(text: string) {
  return {
    sourceFile: 'cv.txt',
    rawText: text,
    contact: {},
    sections: {},
    seniority: 'mid' as const,
    estimatedYearsOfExperience: 5,
    skills: ['react'],
    title: 'Développeur Frontend'
  };
}

test('aiReviewCv returns null when no provider is configured', async () => {
  const service = await makeService();
  assert.equal(await service.aiReviewCv(cvWith('Axel Pierre')), null);
});

test('aiReviewCv surfaces the failure reason for a dead endpoint', async () => {
  const service = await makeService();
  await service.saveProvider(provider());
  const outcome = await service.aiReviewCv(cvWith('Axel Pierre'));
  assert.ok(outcome, 'expected an outcome, not null');
  assert.equal(outcome!.ok, false);
  assert.match((outcome as { error: string }).error, /Network error/);
});

test('probeModels reports unreachable for a dead endpoint', async () => {
  const service = await makeService();
  const h = await service.probeModels(provider());
  assert.equal(h.reachable, false);
  assert.ok(h.error);
});

/* --------------------------- project CV persistence ---------------- */

test('saveCv/getCv/clearCv persist the CV for the whole project', async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
  const cv = cvWith('Axel Pierre');

  const a = new AppService({ userDataDir: dir });
  await a.init();
  assert.equal(a.getCv(), null);
  await a.saveCv(cv);
  assert.deepEqual(a.getCv(), cv);

  // A brand-new service instance (app restart) sees the same CV.
  const b = new AppService({ userDataDir: dir });
  await b.init();
  assert.deepEqual(b.getCv(), cv);

  await b.clearCv();
  assert.equal(b.getCv(), null);
});

/* ------------------------------ search run ------------------------ */

function cvForSearch() {
  return {
    sourceFile: 'cv.txt',
    rawText: '',
    contact: {},
    sections: {},
    seniority: 'mid' as const,
    estimatedYearsOfExperience: 5,
    skills: ['react', 'typescript'],
    title: 'Développeur Frontend'
  };
}

function startRssServer(xml: string): Promise<{ url: string; close: () => void }> {
  return new Promise((resolve) => {
    const server = http.createServer((_req, res) => {
      res.writeHead(200, { 'content-type': 'application/xml' });
      res.end(xml);
    });
    server.listen(0, '127.0.0.1', () => {
      const addr = server.address();
      if (!addr || typeof addr === 'string') throw new Error('no server address');
      resolve({
        url: `http://127.0.0.1:${addr.port}/feed.xml`,
        close: () => {
          server.closeAllConnections?.();
          server.close();
        }
      });
    });
  });
}

async function waitFor(cond: () => boolean, timeoutMs = 5000): Promise<void> {
  const startAt = Date.now();
  while (!cond()) {
    if (Date.now() - startAt > timeoutMs) throw new Error('timeout waiting for condition');
    await new Promise((r) => setTimeout(r, 25));
  }
}

const SEARCH_RSS = `<?xml version="1.0"?>
<rss version="2.0"><channel><title>Jobs</title>
<item><title>Frontend Developer</title><link>http://127.0.0.1/JOB_MID</link><description>React, TypeScript experience required.</description></item>
<item><title>Senior Frontend Developer</title><link>http://127.0.0.1/JOB_SENIOR</link><description>Senior role. React, TypeScript.</description></item>
</channel></rss>`;

test('runSearch without any CV throws a clear error', async () => {
  const service = await makeService();
  await assert.rejects(
    () => service.runSearch({ mode: 'basic', query: 'x', manualBlob: 'Dev | Acme | Paris | https://a.b' }),
    /Aucun CV enregistré/
  );
});

test('runSearch basic mode scores pasted postings and never applies', async () => {
  const opened: string[] = [];
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
  const service = new AppService({ userDataDir: dir, openUrl: async (u) => void opened.push(u) });
  await service.init();
  await service.saveCv(cvForSearch());

  const run = await service.runSearch({
    mode: 'basic',
    query: 'frontend',
    manualBlob: [
      'Frontend Developer | Acme Corp | Paris | https://acme.example/job1',
      'React, TypeScript, 5 ans d’expérience.'
    ].join('\n')
  });

  assert.equal(run.status, 'done');
  assert.equal(run.results.length, 1);
  assert.ok(run.results[0].score > 0.6, `expected a strong fit, got ${run.results[0].score}`);
  assert.equal(run.appliedJobIds.length, 0);
  assert.equal(opened.length, 0);
  // The job is attached to the run for display.
  assert.equal(run.jobs[0].title, 'Frontend Developer');
});

test('runSearch total mode auto-applies eligible jobs from a real RSS feed', async () => {
  const server = await startRssServer(SEARCH_RSS);
  try {
    const opened: string[] = [];
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
    const service = new AppService({ userDataDir: dir, openUrl: async (u) => void opened.push(u) });
    await service.init();
    await service.saveCv(cvForSearch());
    await service.saveSource({ id: 'src_test', label: 'Test feed', url: server.url });

    const run = await service.runSearch({ mode: 'total', query: 'frontend' });

    assert.equal(run.status, 'done');
    assert.equal(run.jobs.length, 2);
    // Only the seniority-matched (mid) job is auto-applied; the senior one is skipped.
    assert.deepEqual(run.appliedJobIds, [run.jobs.find((j) => j.title === 'Frontend Developer')!.id]);
    assert.deepEqual(opened, ['http://127.0.0.1/JOB_MID']);

    const history = (service as unknown as { store: { get(): { applicationHistory: { jobTitle: string; status: string }[] } } }).store.get().applicationHistory;
    assert.equal(history.length, 1);
    assert.equal(history[0].jobTitle, 'Frontend Developer');
    assert.equal(history[0].status, 'submitted');

    // Per-source fetch is logged.
    assert.ok(run.log.some((l) => /Test feed/.test(l.message) && l.level === 'success'));
  } finally {
    server.close();
  }
});

test('runSearch total mode applies to jobs from a JSON API source', async () => {
  // Local server serving a RemoteOK-style payload (bare array).
  let port = 0;
  const server = http.createServer((_req, res) => {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify([
      { position: 'Frontend Developer', company: 'Acme Corp', location: 'Remote', url: `http://127.0.0.1:${port}/JOB_JSON`, description: 'React, TypeScript experience.' },
      { tags: [], description: '' } // stub item, must not break the run
    ]));
  });
  await new Promise<void>((r) => server.listen(0, '127.0.0.1', () => r()));
  port = (server.address() as { port: number }).port;
  try {
    const opened: string[] = [];
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
    const service = new AppService({ userDataDir: dir, openUrl: async (u) => void opened.push(u) });
    await service.init();
    await service.saveCv(cvForSearch());
    await service.saveSource({ id: 'src_json', label: 'RemoteOK', url: `http://127.0.0.1:${port}/api`, kind: 'json' });

    const run = await service.runSearch({ mode: 'total', query: 'frontend' });

    assert.equal(run.status, 'done');
    // The stub item is dropped; only the real job remains and gets applied.
    assert.equal(run.jobs.length, 1);
    const real = run.jobs.find((j) => j.title === 'Frontend Developer')!;
    assert.deepEqual(run.appliedJobIds, [real.id]);
    assert.deepEqual(opened, [`http://127.0.0.1:${port}/JOB_JSON`]);
    assert.ok(run.log.some((l) => /RemoteOK/.test(l.message) && l.level === 'success'));
  } finally {
    server.closeAllConnections?.();
    server.close();
  }
});

test('runSearch applies the geographic filter before scoring and applying', async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
  const service = new AppService({ userDataDir: dir });
  await service.init();
  await service.saveCv(cvForSearch());

  const blob = [
    'Frontend Developer | Acme Paris | Paris, France | https://a.b/paris',
    'React, TypeScript.',
    '',
    'Frontend Developer | Berlin Startup | Berlin, Germany | https://a.b/berlin',
    'React, TypeScript.'
  ].join('\n');

  const run = await service.runSearch({
    mode: 'basic',
    query: 'frontend',
    manualBlob: blob,
    location: { country: 'France' }
  });

  assert.equal(run.status, 'done');
  assert.equal(run.jobs.length, 1); // the Berlin posting is filtered out
  assert.equal(run.jobs[0].location, 'Paris, France');
  assert.equal(run.results.length, 1);
  assert.ok(run.log.some((l) => /Filtre géographique/.test(l.message)));
});

test('a city filter keeps postings that name the city without naming the country', async () => {
  const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
  const service = new AppService({ userDataDir: dir });
  await service.init();
  await service.saveCv(cvForSearch());

  const blob = [
    'Développeur React | Studio | — | https://a.b/paris',
    'Équipe produit à Paris. React, TypeScript.',
    '',
    'Senior React Engineer | Studio | — | https://a.b/london',
    'Senior role in London. React, TypeScript.'
  ].join('\n');

  const run = await service.runSearch({
    mode: 'basic',
    query: 'react',
    manualBlob: blob,
    location: { country: 'France', region: 'Paris' }
  });

  assert.equal(run.jobs.length, 1); // the city decides; London is out
  assert.ok(run.jobs[0].description.includes('Paris'));
});

test('runSearch hybrid mode gates each eligible job on user approval', async () => {
  const server = await startRssServer(SEARCH_RSS);
  try {
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
    const statuses: SearchRun[] = [];
    const service = new AppService({
      userDataDir: dir,
      onSearchStatus: (r) => statuses.push(r)
    });
    await service.init();
    await service.saveCv(cvForSearch());
    await service.saveSource({ id: 'src_test', label: 'Test feed', url: server.url });

    const pending = service.runSearch({ mode: 'hybrid', query: 'frontend' });

    // Latest snapshot that actually carries a pending approval (the first
    // 'awaiting-approval' emit happens before pendingApproval is set).
    const gate = () => statuses.filter((s) => s.status === 'awaiting-approval' && s.pendingApproval).at(-1);

    // First gate: the best-scoring (mid) job.
    await waitFor(() => gate()?.pendingApproval?.title === 'Frontend Developer');
    service.respondApproval(gate()!.id, gate()!.pendingApproval!.jobId, true);

    // Second gate: the senior job (presented, not auto-applied).
    await waitFor(() => gate()?.pendingApproval?.title === 'Senior Frontend Developer');
    service.respondApproval(gate()!.id, gate()!.pendingApproval!.jobId, false);

    const run = await pending;
    assert.equal(run.status, 'done');
    assert.deepEqual(run.appliedJobIds, [run.jobs.find((j) => j.title === 'Frontend Developer')!.id]);
  } finally {
    server.close();
  }
});

test('runSearch with no sources ends in a clean error run', async () => {
  const service = await makeService();
  await service.saveCv(cvForSearch());
  const run = await service.runSearch({ mode: 'basic', query: 'frontend' });
  assert.equal(run.status, 'error');
  assert.ok(run.log.some((l) => l.level === 'error' && /Aucune source/.test(l.message)));
});

test('runSearch tolerates a dead RSS feed alongside a working manual blob', async () => {
  const service = await makeService();
  await service.saveCv(cvForSearch());
  // Port 9 (discard): nothing listens there.
  await service.saveSource({ id: 'src_dead', label: 'Dead feed', url: 'http://127.0.0.1:9/feed.xml' });

  const run = await service.runSearch({
    mode: 'basic',
    query: 'frontend',
    manualBlob: 'Frontend Developer | Acme | Paris | https://acme.example/job1\nReact, TypeScript.'
  });

  assert.equal(run.status, 'done');
  assert.equal(run.results.length, 1);
  assert.ok(run.log.some((l) => l.level === 'warn' && /Dead feed/.test(l.message)));
});

/* --------------------------- France Travail source ------------------ */

test('saveSource rejects a France Travail source without credentials', async () => {
  const service = await makeService();
  await assert.rejects(
    () =>
      service.saveSource({ id: 'src_ft', label: 'France Travail', url: '', kind: 'france-travail' }),
    /client ID et le secret sont requis/
  );
});

test('runSearch total mode applies to jobs from a France Travail source', async () => {
  // Stub the global fetch: token endpoint + search endpoint (the service
  // builds FranceTravailJobSource with the real fetch, so we intercept it).
  const ftPayload = JSON.stringify({
    resultats: [
      {
        id: '209WHZN',
        intitule: 'Frontend Developer',
        description: 'React, TypeScript. Télétravail possible.',
        typeContratLibelle: 'CDI',
        lieuTravail: { libelle: 'Paris', codePostal: '75001' },
        entreprise: { nom: 'Acme SAS' }
      }
    ]
  });
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async (input: unknown) => {
    const url = String(input);
    if (url.includes('access_token')) {
      return new Response(JSON.stringify({ access_token: 'tok-test' }), { status: 200 });
    }
    assert.match(url, /v2\/offres\/search/);
    return new Response(ftPayload, { status: 200 });
  }) as typeof fetch;

  try {
    const opened: string[] = [];
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), 'gotowork-test-'));
    const service = new AppService({ userDataDir: dir, openUrl: async (u) => void opened.push(u) });
    await service.init();
    await service.saveCv(cvForSearch());
    await service.saveSource({
      id: 'src_ft',
      label: 'France Travail',
      url: '',
      kind: 'france-travail',
      clientId: 'cid',
      clientSecret: 'sec'
    });

    const run = await service.runSearch({ mode: 'total', query: 'frontend' });

    assert.equal(run.status, 'done');
    assert.equal(run.jobs.length, 1);
    assert.equal(run.jobs[0].company, 'Acme SAS');
    assert.equal(run.jobs[0].location, 'Paris 75001');
    // Mid-level CV + mid posting → auto-applied; the application link opens.
    assert.deepEqual(run.appliedJobIds, [run.jobs[0].id]);
    assert.deepEqual(opened, ['https://candidat.francetravail.fr/offres/recherche/detail/209WHZN']);
    assert.ok(run.log.some((l) => /France Travail/.test(l.message) && l.level === 'success'));
  } finally {
    globalThis.fetch = realFetch;
  }
});
