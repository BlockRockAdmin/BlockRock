import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";
import { test } from "node:test";
import ts from "typescript";

// Esegue il modulo TypeScript reale con il runner standard di Node.
const source = await readFile(new URL("../src/domain/journey.ts", import.meta.url), "utf8");
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 },
});
const {
  emptyJourney,
  parseJourney,
  parseImport,
  exportJourney,
  mergeJourney,
  parseSnapshot,
  timestamp,
  emptyPrismValues,
  maxPrismEntries,
} = await import(`data:text/javascript;base64,${Buffer.from(outputText).toString("base64")}`);
const step = { id: "step-1", action: "Sono uscito", createdAt: "2026-11-05T12:00:00.000Z" };
const goal = {
  id: "goal-1",
  title: "Suonare",
  nextStep: "Dieci minuti",
  area: "personal",
  done: false,
};

test("export/import conserva tutti i dati e lo stato della pausa", () => {
  const journey = {
    ...emptyJourney(),
    paused: true,
    steps: [step],
    goals: [goal],
    interests: ["Musica"],
  };
  assert.deepEqual(parseImport(exportJourney(journey)), journey);
});
test("migrazione del prototipo conserva identificatori e date", () => {
  assert.deepEqual(parseImport(JSON.stringify([step])), { ...emptyJourney(), steps: [step] });
});
test("nessuna migrazione parziale silenziosa di elementi corrotti", () => {
  assert.throws(() =>
    parseImport(JSON.stringify([step, { ...step, id: "other", createdAt: "non una data" }])),
  );
});
test("date impossibili, senza fuso e prima del 1970 sono rifiutate", () => {
  for (const value of [
    "2026-02-30T12:00:00Z",
    "2026-11-05",
    "2026-11-05T12:00:00",
    "1969-01-01T00:00:00Z",
    "2026-11-05T24:00:00Z",
  ])
    assert.throws(() => timestamp(value), value);
  assert.equal(timestamp("2026-11-05T12:00:00+01:00"), "2026-11-05T12:00:00+01:00");
});
test("file, versioni o campi sconosciuti sono rifiutati", () => {
  for (const value of [
    "broken",
    "{}",
    JSON.stringify({ ...emptyJourney(), version: 7 }),
    JSON.stringify({ format: "other", exportedAt: step.createdAt, journey: emptyJourney() }),
  ])
    assert.throws(() => parseImport(value));
  assert.throws(() => parseJourney({ ...emptyJourney(), userId: "other" }));
});
test("limite di importazione misurato in byte UTF-8", () => {
  assert.throws(() => parseImport("à".repeat(1_000_001)), /troppo grande/);
});
test("non accetta coercizioni di booleani o revisioni", () => {
  assert.throws(() => parseJourney({ ...emptyJourney(), paused: "false" }));
  assert.throws(() =>
    parseSnapshot({ journey: emptyJourney(), revision: "1", updatedAt: step.createdAt }),
  );
});
test("identificatori duplicati e interessi equivalenti sono rifiutati", () => {
  assert.throws(() => parseJourney({ ...emptyJourney(), steps: [step, step] }));
  assert.throws(() => parseJourney({ ...emptyJourney(), goals: [goal, goal] }));
  assert.throws(() => parseJourney({ ...emptyJourney(), interests: ["Musica", "musica"] }));
});
test("testi vuoti, caratteri di controllo e ID pericolosi sono rifiutati", () => {
  for (const action of [" ", "a".repeat(121), "test\u0000"])
    assert.throws(() => parseJourney({ ...emptyJourney(), steps: [{ ...step, action }] }));
  assert.throws(() => parseJourney({ ...emptyJourney(), steps: [{ ...step, id: "../x" }] }));
});
test("campi obiettivo e confini delle aree sono validati", () => {
  assert.throws(() => parseJourney({ ...emptyJourney(), goals: [{ ...goal, area: "risk" }] }));
  assert.throws(() => parseJourney({ ...emptyJourney(), goals: [{ ...goal, done: 1 }] }));
  assert.deepEqual(
    parseJourney({ ...emptyJourney(), goals: [{ ...goal, area: "stability" }] }).goals[0].area,
    "stability",
  );
});
test("unione idempotente: non duplica elementi, conserva la pausa attuale", () => {
  const current = { ...emptyJourney(), paused: true, steps: [step], interests: ["Musica"] };
  const incoming = {
    ...emptyJourney(),
    steps: [step, { ...step, id: "step-2" }],
    goals: [goal],
    interests: ["musica", "Cucina"],
  };
  const merged = mergeJourney(current, incoming);
  assert.equal(merged.steps.length, 2);
  assert.equal(merged.paused, true);
  assert.equal(merged.interests.length, 2);
  assert.deepEqual(mergeJourney(merged, incoming), merged);
  assert.equal(current.steps.length, 1);
});
test("unione di due versioni dello stesso elemento richiede scelta esplicita", () => {
  const current = { ...emptyJourney(), steps: [step] };
  assert.throws(
    () => mergeJourney(current, { ...emptyJourney(), steps: [{ ...step, action: "Modificato" }] }),
    /stesso ID/,
  );
  assert.equal(current.steps[0].action, "Sono uscito");
});
test("nessuna mutazione condivisa dopo unione o parsing", () => {
  const original = { ...emptyJourney(), steps: [step] };
  const merged = mergeJourney(original, emptyJourney());
  merged.steps[0].action = "Nuovo";
  assert.equal(original.steps[0].action, "Sono uscito");
});
test("limiti di archiviazione non vengono superati dopo unione", () => {
  const current = {
    ...emptyJourney(),
    interests: Array.from({ length: 50 }, (_, n) => `interesse-${n}`),
  };
  assert.throws(() => mergeJourney(current, { ...emptyJourney(), interests: ["ancora uno"] }));
  assert.throws(() =>
    parseJourney({
      ...emptyJourney(),
      goals: Array.from({ length: 101 }, (_, n) => ({ ...goal, id: `goal-${n}` })),
    }),
  );
});

test("testi Unicode e prossimo passo su più righe rimangono esportabili", () => {
  const journey = {
    ...emptyJourney(),
    steps: [{ ...step, action: "🌱".repeat(100) }],
    goals: [{ ...goal, nextStep: "Prima un gesto\nPoi scelgo il resto" }],
    interests: ["Straße", "STRASSE"],
  };
  assert.deepEqual(parseImport(exportJourney(journey)), journey);
});

const reading = {
  id: "prism-1", createdAt: "2026-12-02T10:00:00Z",
  values: { ...emptyPrismValues(), amore: "equilibrio", risorse: "pressione" },
  note: "Una scelta personale\nUna nota facoltativa 🌱",
};
test("lo storico del prisma sopravvive a esportazione e ripristino senza mutazioni condivise", () => {
  const original = { ...emptyJourney(), prismHistory: [reading] };
  const restored = parseImport(exportJourney(original));
  assert.deepEqual(restored, original);
  restored.prismHistory[0].values.risorse = "equilibrio";
  assert.equal(original.prismHistory[0].values.risorse, "pressione");
});
test("percorsi, snapshot e backup versione 2 migrano senza perdere i dati", () => {
  const legacy = { version: 2, paused: true, steps: [step], goals: [goal], interests: ["Musica"] };
  const migrated = { ...legacy, version: 3, prismHistory: [] };
  assert.deepEqual(parseJourney(legacy), migrated);
  assert.deepEqual(parseSnapshot({ journey: legacy, revision: 4, updatedAt: step.createdAt }).journey, migrated);
  assert.deepEqual(parseImport(JSON.stringify({format: "blockrock-nexus", exportedAt: step.createdAt, journey: legacy})), migrated);
  assert.equal(legacy.version, 2);
  assert.throws(() => parseJourney({ ...legacy, prismHistory: [reading] }));
});
test("lo storico non può essere omesso nella versione 3", () => {
  const { prismHistory, ...incomplete } = emptyJourney();
  assert.deepEqual(prismHistory, []);
  assert.throws(() => parseJourney(incomplete));
});
test("lo storico rifiuta letture duplicate, valutazioni e note non valide", () => {
  assert.throws(() => parseJourney({ ...emptyJourney(), prismHistory: [reading, reading] }));
  for (const invalid of [
    { ...reading, values: { ...reading.values, risorse: "guadagno" } },
    { ...reading, values: { ...reading.values, risorse: 1 } },
    { ...reading, values: { ...reading.values, punteggio: 100 } },
    { ...reading, createdAt: "2026-02-30T10:00:00Z" },
    { ...reading, note: "x".repeat(501) },
    { ...reading, note: "nota\u0000" },
    { ...reading, userId: "another-account" },
  ]) assert.throws(() => parseJourney({ ...emptyJourney(), prismHistory: [invalid] }));
  assert.doesNotThrow(() => parseJourney({ ...emptyJourney(), prismHistory: [{ ...reading, note: "🌱".repeat(500) }] }));
});
test("l'unione aggiunge le letture senza duplicare e rifiuta ID modificati", () => {
  const current = { ...emptyJourney(), prismHistory: [reading] };
  const incoming = { ...emptyJourney(), prismHistory: [reading, {...reading, id: "prism-2"}] };
  const merged = mergeJourney(current, incoming);
  assert.equal(merged.prismHistory.length, 2);
  assert.deepEqual(mergeJourney(merged, incoming), merged);
  assert.throws(() => mergeJourney(current, { ...emptyJourney(), prismHistory: [{...reading, note: "Altra versione"}] }), /stesso ID/);
  assert.deepEqual(mergeJourney(current, parseJourney({version: 2, paused: false, steps: [], goals: [], interests: []})), current);
});
test("il limite dello storico blocca l'aggiunta senza troncare le letture", () => {
  const full = { ...emptyJourney(), prismHistory: Array.from({length: maxPrismEntries}, (_, i) => ({...reading, id: `prism-${i}`})) };
  assert.equal(parseJourney(full).prismHistory.length, maxPrismEntries);
  assert.throws(() => mergeJourney(full, {...emptyJourney(), prismHistory: [{...reading, id: "one-more"}]}));
  assert.equal(full.prismHistory.length, maxPrismEntries);
});
