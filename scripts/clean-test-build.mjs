/**
 * Removes the compiled test output before `npm test` rebuilds it.
 *
 * Without this, a test file deleted from `test/` leaves its compiled `.js` in
 * `dist/test/test/`, and the runner keeps executing a test whose source no
 * longer exists (it fails against the code that was removed). Cleaning first
 * makes `npm test` describe exactly the sources currently in `test/`.
 */
import fs from 'node:fs';
import path from 'node:path';

const target = path.join('dist', 'test');
fs.rmSync(target, { recursive: true, force: true });
