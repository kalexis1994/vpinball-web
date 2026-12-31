import manifest from './manifest.json' with { type: 'json' };
import { loadEngine } from './online/verifier/engine.mjs';
import { verificationHandler } from './online/verifier/functions.mjs';

export default verificationHandler(manifest, loadEngine());
