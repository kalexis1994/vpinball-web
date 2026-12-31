import manifest from './manifest.json' with { type: 'json' };
import { catalogHandler } from './online/verifier/functions.mjs';

export default catalogHandler(manifest);
