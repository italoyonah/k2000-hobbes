// Load and register ALL Hobbes Pattern.prototype hooks and transpiler plugins
// BEFORE running official upstream Strudel test suites!
import { registerHobbesControls, registerHobbesTranspilerPlugin } from "../src/index.mjs";
registerHobbesControls();
registerHobbesTranspilerPlugin();
