import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";
import { test } from "node:test";
import ts from "typescript";

const source = await readFile(new URL("../src/domain/gatewayView.ts", import.meta.url), "utf8");
const { outputText } = ts.transpileModule(source, { compilerOptions: { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2020 } });
const { emptyGatewayFilters, selectGatewayItems } = await import(`data:text/javascript;base64,${Buffer.from(outputText).toString("base64")}`);
const entry = { title: "Consulenza café", kind: "impegno", status: "previsto", note: "Rimborso da verificare", amountCents: 4250, amountLabel: "Rata contrattuale indicata", documentedDate: "2026-12-10", dateLabel: "Prima rata indicata", reference: "Accordo.pdf" };
const items = [entry, { ...entry, title: "Casa", kind: "necessita", status: "in_corso", documentedDate: null, amountCents: null }, { ...entry, title: "Bolletta", kind: "spesa", status: "concluso", documentedDate: "2026-12-01" }, { ...entry, title: "Altra rata" }];
const select = (overrides = {}) => selectGatewayItems(items, { ...emptyGatewayFilters(), ...overrides }).map(({ index }) => index);

test("ricerca parole in titolo, nota e riferimento senza differenze di accenti o maiuscole", () => {
  assert.deepEqual(select({ query: "  CAFÈ   accòrdo.PDF  " }), [0]);
  assert.deepEqual(select({ query: "casa rimborso" }), [1]);
  assert.deepEqual(select({ query: "necessità" }), [1]);
  assert.deepEqual(select({ query: "senza corrispondenze" }), []);
});

test("combina categoria, stato e presenza della data senza trasformare le voci", () => {
  assert.deepEqual(select({ kind: "impegno", status: "previsto", dates: "present" }), [0, 3]);
  assert.deepEqual(select({ kind: "impegno", status: "concluso" }), []);
  assert.deepEqual(select({ dates: "missing" }), [1]);
  assert.deepEqual(select({ dates: "present" }), [0, 2, 3]);
  const result = selectGatewayItems(items, emptyGatewayFilters());
  assert.equal(result[0].item, entry);
  assert.equal(result[1].item.amountCents, null);
  assert.equal(result[0].item.dateLabel, "Prima rata indicata");
});

test("intervallo inclusivo sulle date documentate: esclude date assenti e rifiuta estremi invertiti", () => {
  assert.deepEqual(select({ from: "2026-12-01", to: "2026-12-10" }), [0, 2, 3]);
  assert.deepEqual(select({ from: "2026-12-10", to: "2026-12-10" }), [0, 3]);
  assert.deepEqual(select({ to: "2026-12-01" }), [2]);
  assert.deepEqual(select({ from: "2026-12-11" }), []);
  assert.deepEqual(select({ from: "2026-12-10", to: "2026-12-01" }), []);
});

test("ordinamento stabile: date assenti in fondo in entrambe le direzioni, fonte invariata", () => {
  const before = structuredClone(items);
  assert.deepEqual(select({ order: "date-asc" }), [2, 0, 3, 1]);
  assert.deepEqual(select({ order: "date-desc" }), [0, 3, 2, 1]);
  assert.deepEqual(select(), [0, 1, 2, 3]);
  assert.deepEqual(items, before);
});
