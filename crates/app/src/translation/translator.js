// The page that translates, never shown: Mozilla's Bergamot engine, run as
// WebAssembly, with the models of the pairs of languages asked for. Its
// files are those of the profile, served to this page alone (see
// `engine::LocalFile`); nothing it is given leaves it.
//
// The browser calls `translate(route, items)`: `route` is the models to go
// through, one or two (through English), each `{ from, to, files }` where
// `files` names each file of the model by its kind; `items` is the texts,
// each `{ text, html }`. It gives what each text became, in their order.
'use strict';

(() => {
  // How each kind of file is laid out in the engine's memory.
  const ALIGNMENT = { model: 256, lex: 64, vocab: 64, srcvocab: 64, trgvocab: 64 };
  // How the engine runs a model, as Firefox runs it.
  const CONFIG = {
    'beam-size': '1',
    normalize: '1.0',
    'word-penalty': '0',
    'max-length-break': '128',
    'mini-batch-words': '1024',
    workspace: '128',
    'max-length-factor': '2.0',
    'skip-cost': 'true',
    'cpu-threads': '0',
    quiet: 'true',
    'quiet-translation': 'true',
    alignment: 'soft',
  };

  let engine = null;
  let service = null;
  const models = new Map();

  const fetchBytes = async (path) => {
    const response = await fetch(path, { cache: 'no-store' });
    if (!response.ok) throw new Error(`${path} is missing`);
    return response.arrayBuffer();
  };

  const loadEngine = () => {
    if (!engine) {
      engine = fetchBytes('/engine/bergamot-translator.wasm').then(
        (wasmBinary) =>
          new Promise((resolve, reject) => {
            const bergamot = loadBergamot({
              // It grows as the models need.
              INITIAL_MEMORY: 41943040,
              print() {},
              printErr() {},
              onAbort() {
                reject(new Error('the engine stopped'));
              },
              async onRuntimeInitialized() {
                await Promise.resolve();
                resolve(bergamot);
              },
              wasmBinary,
            });
          }),
      );
      engine.catch(() => {
        engine = null;
      });
    }
    return engine;
  };

  const config = (settings) =>
    '\n' +
    Object.entries(settings)
      .map(([key, value]) => `            ${key}: ${value}\n`)
      .join('') +
    '            ';

  const loadModel = (bergamot, step) => {
    const key = `${step.from}-${step.to}`;
    if (!models.has(key)) {
      const loading = (async () => {
        const memory = {};
        for (const [kind, file] of Object.entries(step.files)) {
          const bytes = new Uint8Array(await fetchBytes(file.path));
          const aligned = new bergamot.AlignedMemory(bytes.byteLength, ALIGNMENT[kind] || 64);
          aligned.getByteArrayView().set(bytes);
          memory[kind] = aligned;
        }
        const vocabs = new bergamot.AlignedMemoryList();
        if (memory.vocab) {
          vocabs.push_back(memory.vocab);
        } else {
          vocabs.push_back(memory.srcvocab);
          vocabs.push_back(memory.trgvocab);
        }
        // The name of the weights' file says how their numbers are stored.
        const precision = step.files.model.name.endsWith('intgemm8.bin')
          ? 'int8shiftAll'
          : 'int8shiftAlphaAll';
        return new bergamot.TranslationModel(
          step.from,
          step.to,
          config({ ...CONFIG, 'gemm-precision': precision }),
          memory.model,
          memory.lex || null,
          vocabs,
          null,
        );
      })();
      models.set(key, loading);
      loading.catch(() => models.delete(key));
    }
    return models.get(key);
  };

  globalThis.translate = async (route, items) => {
    const bergamot = await loadEngine();
    const loaded = [];
    for (const step of route) loaded.push(await loadModel(bergamot, step));
    if (!service) service = new bergamot.BlockingService({ cacheSize: 0 });
    const results = items.map((item) => item.text);
    const messages = new bergamot.VectorString();
    const options = new bergamot.VectorResponseOptions();
    const sent = [];
    // The space around a text is kept as it is: the engine drops it.
    const around = items.map((item) => item.text.match(/^(\s*)([\s\S]*?)(\s*)$/));
    try {
      items.forEach((item, at) => {
        // Empty text breaks the engine.
        if (!/\S/.test(item.text)) return;
        messages.push_back(around[at][2]);
        options.push_back({ qualityScores: false, alignment: true, html: Boolean(item.html) });
        sent.push(at);
      });
      if (sent.length === 0) return results;
      const responses =
        loaded.length === 1
          ? service.translate(loaded[0], messages, options)
          : service.translateViaPivoting(loaded[0], loaded[1], messages, options);
      try {
        sent.forEach((at, index) => {
          const [, before, , after] = around[at];
          results[at] = before + responses.get(index).getTranslatedText() + after;
        });
      } finally {
        responses.delete();
      }
      return results;
    } finally {
      messages.delete();
      options.delete();
    }
  };

  // Loads the engine and the models of `route` ahead of the first text.
  globalThis.prepare = async (route) => {
    const bergamot = await loadEngine();
    for (const step of route) await loadModel(bergamot, step);
    return true;
  };
})();
