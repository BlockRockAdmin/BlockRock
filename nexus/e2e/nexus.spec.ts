import { test, expect } from "@playwright/test";
import type { Page } from "@playwright/test";
import { readFile } from "node:fs/promises";

const password = "nexus-test-password-123";
let accountNumber = 0;
async function register(page: Page) {
  const username = `test-${Date.now()}-${accountNumber++}`;
  await page.goto("/");
  await page.getByRole("button", { name: "Crea account", exact: true }).click();
  await page.getByLabel("Come vuoi essere chiamato").fill("Andrea");
  await page.getByLabel("Nome utente").fill(username);
  await page.getByLabel("Password", { exact: false }).fill(password);
  await page.getByLabel("Codice di invito").fill("nexus-e2e-invitation-not-a-real-secret");
  await page.getByRole("button", { name: "Crea il mio spazio" }).click();
  await expect(
    page.getByRole("heading", { name: "Conserva la chiave del tuo spazio." }),
  ).toBeVisible();
  const recovery = (await page.locator(".recovery-card code").textContent())!;
  await page.getByRole("button", { name: "L’ho conservato, continua" }).click();
  await expect(page.getByRole("button", { name: "Ho cucinato qualcosa" })).toBeEnabled();
  return { username, recovery };
}
async function login(page: Page, username: string, nextPassword = password) {
  await page.goto("/");
  await page.getByLabel("Nome utente").fill(username);
  await page.getByLabel("Password", { exact: false }).fill(nextPassword);
  await page.getByRole("button", { name: "Entra nel tuo spazio" }).click();
  await expect(page.getByRole("button", { name: "Ho cucinato qualcosa" })).toBeEnabled();
}
async function record(page: Page, action: string) {
  await page.getByLabel("Oppure un gesto tuo").fill(action);
  await page.getByRole("button", { name: "Segna +1", exact: true }).click();
  await expect(page.locator(".entries strong", { hasText: action })).toBeVisible();
  await expect(page.getByRole("button", { name: "Sincronizza ora" })).toBeEnabled();
}
async function dataPage(page: Page) {
  await page.getByRole("button", { name: "Dati e account", exact: true }).click();
}
async function exportData(page: Page) {
  const downloading = page.waitForEvent("download");
  await page.getByRole("button", { name: "Scarica il mio percorso" }).click();
  const path = await (await downloading).path();
  return JSON.parse(await readFile(path!, "utf8"));
}

test("passi, modifica, rimozione annullabile, obiettivi separati e pausa", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await register(page);
  await record(page, "Una passeggiata");
  await page.getByRole("button", { name: "Modifica: Una passeggiata", exact: true }).click();
  await page.getByLabel("Modifica gesto").fill("Una passeggiata al parco");
  await page.getByRole("button", { name: "Salva gesto", exact: true }).click();
  await expect(page.locator(".entries strong")).toHaveText("Una passeggiata al parco");
  await page
    .getByRole("button", { name: "Rimuovi: Una passeggiata al parco", exact: true })
    .click();
  await expect(page.locator(".entries strong")).toHaveCount(0);
  await page.getByRole("button", { name: "Annulla ultima modifica" }).click();
  await expect(page.locator(".entries strong")).toHaveText("Una passeggiata al parco");
  await page.getByRole("button", { name: "La mia direzione", exact: true }).click();
  await page.getByLabel("Un tuo interesse").fill("Musica");
  await page.getByRole("button", { name: "Aggiungi interesse", exact: true }).click();
  await expect(page.locator(".chips")).toContainText("Musica");
  await page.getByLabel("Cosa vuoi provare a fare?").fill("Riprendere la chitarra");
  await page.getByLabel("Qual è il prossimo piccolo passo?").fill("Dieci minuti, quando mi va");
  await page.getByRole("button", { name: "Aggiungi obiettivo", exact: true }).click();
  await page.getByRole("button", { name: "Segna come concluso" }).click();
  await expect(page.locator(".goal-card")).toContainText("Concluso, a modo tuo");
  await page.getByRole("button", { name: "Riapri", exact: true }).click();
  await expect(page.locator(".goal-card")).toContainText("Una direzione aperta");
  await page.getByRole("button", { name: "Stabilità", exact: true }).click();
  await expect(page.locator(".goal-card")).toHaveCount(0);
  await page.getByLabel("Cosa vuoi provare a fare?").fill("Capire le mie spese");
  await page.getByRole("button", { name: "Aggiungi obiettivo", exact: true }).click();
  await dataPage(page);
  await page.getByRole("button", { name: "Metti in pausa", exact: true }).click();
  await page.getByRole("button", { name: "Oggi", exact: true }).click();
  await expect(page.getByRole("button", { name: "Ho cucinato qualcosa" })).toBeDisabled();
  await page.getByRole("button", { name: "Riprendi il percorso", exact: true }).click();
  await expect(page.getByRole("button", { name: "Ho cucinato qualcosa" })).toBeEnabled();
  await page.screenshot({ path: "test-results/nexus-desktop.png", fullPage: true });
  expect(errors).toEqual([]);
});

test("due dispositivi: sincronizzazione, bozza offline, conflitto e scelta della versione", async ({
  browser,
  page,
}) => {
  const account = await register(page);
  await record(page, "Primo dispositivo");
  const second = await browser.newContext();
  const other = await second.newPage();
  try {
    await login(other, account.username);
    await expect(other.locator(".entries strong")).toHaveText("Primo dispositivo");
    await record(other, "Secondo dispositivo");
    await page.getByRole("button", { name: "Sincronizza ora" }).click();
    await expect(page.locator(".entries strong")).toHaveCount(2);
    await page.context().setOffline(true);
    await record(page, "Bozza da conservare");
    await expect(page.getByRole("alert")).toContainText("Servizio non raggiungibile");
    await record(other, "Una modifica dal server");
    await page.context().setOffline(false);
    await page.getByRole("button", { name: "Sincronizza ora" }).click();
    await expect(
      page.getByRole("heading", { name: "Conserviamo la versione giusta." }),
    ).toBeVisible();
    await page.reload();
    await expect(page.locator(".entries")).toContainText("Bozza da conservare");
    await expect(
      page.getByRole("heading", { name: "Conserviamo la versione giusta." }),
    ).toBeVisible();
    await page.getByLabel("Voglio sostituire il percorso sul server").check();
    await page
      .getByRole("button", { name: "Sostituisci la versione sul server", exact: true })
      .click();
    await expect(page.locator(".conflict-card")).toHaveCount(0);
    await other.getByRole("button", { name: "Sincronizza ora" }).click();
    await expect(other.locator(".entries")).toContainText("Bozza da conservare");
    await expect(other.locator(".entries")).not.toContainText("Una modifica dal server");
  } finally {
    await second.close();
  }
});

test("esporta, anteprima, ripristina, migra i vecchi passi e rifiuta file corrotti", async ({
  page,
}) => {
  await page.addInitScript(() =>
    localStorage.setItem(
      "blockrock.recovery-steps.v1",
      JSON.stringify([
        { id: "legacy-1", action: "Vecchio gesto", createdAt: "2026-11-01T08:00:00Z" },
      ]),
    ),
  );
  await register(page);
  await record(page, "Gesto da esportare");
  await dataPage(page);
  const backup = await exportData(page);
  expect(backup.journey.steps).toHaveLength(1);
  expect(JSON.stringify(backup)).not.toContain(password);
  await page.getByLabel("Scegli un backup Nexus").setInputFiles({
    name: "backup.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(backup)),
  });
  await expect(page.locator(".import-preview")).toContainText("1 passi");
  await page.getByRole("button", { name: "Conferma ripristino" }).click();
  expect((await exportData(page)).journey.steps).toHaveLength(1);
  await page.getByLabel("Scegli un backup Nexus").setInputFiles({
    name: "rotto.json",
    mimeType: "application/json",
    buffer: Buffer.from("{rotto"),
  });
  await expect(page.locator(".import-card [role=alert]")).toBeVisible();
  expect((await exportData(page)).journey.steps).toHaveLength(1);
  await page.getByRole("button", { name: "Esamina i vecchi passi" }).click();
  await page.getByRole("button", { name: "Conferma ripristino" }).click();
  expect((await exportData(page)).journey.steps).toHaveLength(2);
  expect(
    await page.evaluate(() => localStorage.getItem("blockrock.recovery-steps.v1")),
  ).not.toBeNull();
  const replacement = { ...backup, journey: { ...backup.journey, paused: true, steps: [] } };
  await page.getByLabel("Scegli un backup Nexus").setInputFiles({
    name: "sostituzione.json",
    mimeType: "application/json",
    buffer: Buffer.from(JSON.stringify(replacement)),
  });
  await page.getByLabel("Sostituisci tutto il percorso con questo file").check();
  await page.getByRole("button", { name: "Conferma ripristino" }).click();
  const restored = await exportData(page);
  expect(restored.journey.steps).toHaveLength(0);
  expect(restored.journey.paused).toBe(true);
});

test("recupero account, cambio password, logout e cancellazione", async ({ page }) => {
  const account = await register(page);
  await record(page, "Un passo da ritrovare");
  await page.getByRole("button", { name: "Esci", exact: true }).click();
  await page.getByRole("button", { name: "Hai dimenticato la password?" }).click();
  await page.getByLabel("Nome utente").fill(account.username);
  await page.getByLabel("Codice di recupero", { exact: true }).fill(account.recovery);
  await page.getByLabel("Nuova password", { exact: false }).fill("recovered-password-123");
  await page.getByRole("button", { name: "Recupera account", exact: true }).click();
  await expect(page.locator(".recovery-card code")).not.toHaveText(account.recovery);
  await page.getByRole("button", { name: "L’ho conservato, continua" }).click();
  await expect(page.locator(".entries")).toContainText("Un passo da ritrovare");
  await dataPage(page);
  await page.getByLabel("Password attuale").fill("recovered-password-123");
  await page.getByLabel("Nuova password", { exact: true }).fill("changed-password-1234");
  await page.getByRole("button", { name: "Aggiorna password", exact: true }).click();
  await expect(page.locator(".recovery-card")).toBeVisible();
  await page.getByRole("button", { name: "L’ho conservato, continua" }).click();
  await page.getByRole("button", { name: "Esci", exact: true }).click();
  await login(page, account.username, "changed-password-1234");
  await dataPage(page);
  await page.getByRole("button", { name: "Voglio eliminare l’account" }).click();
  await page.getByLabel("Password per confermare").fill("changed-password-1234");
  await page.getByLabel("Scrivi ELIMINA").fill("ELIMINA");
  await page.getByRole("button", { name: "Elimina definitivamente", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Bentornato in Nexus" })).toBeVisible();
  await expect(page.getByRole("status")).toContainText("Account e percorso eliminati");
});

test("interfaccia mobile: nessun overflow, accesso e navigazione", async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto("/");
  await page.screenshot({ path: "test-results/nexus-mobile-accesso.png", fullPage: true });
  await register(page);
  await record(page, "Un gesto dal telefono");
  for (const name of ["La mia direzione", "Stabilità", "Dati e account", "Oggi"]) {
    await page.getByRole("button", { name, exact: true }).click();
    expect(
      await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth),
    ).toBe(true);
  }
  await page.screenshot({ path: "test-results/nexus-mobile.png", fullPage: true });
});

test("storage pieno: segnala la bozza in memoria e ritrova i passi dopo il rinnovo della sessione", async ({
  browser,
  page,
}) => {
  const account = await register(page);
  await page.evaluate(() => {
    Storage.prototype.setItem = () => {
      throw new DOMException("Quota piena", "QuotaExceededError");
    };
  });
  await page.context().setOffline(true);
  await record(page, "Bozza senza spazio locale");
  await expect(page.getByRole("status").filter({ hasText: "Il browser non riesce" })).toBeVisible();
  const otherContext = await browser.newContext();
  const other = await otherContext.newPage();
  try {
    await login(other, account.username);
    await dataPage(other);
    await other.getByLabel("Password attuale").fill(password);
    await other.getByLabel("Nuova password", { exact: true }).fill("quota-renew-password-123");
    await other.getByRole("button", { name: "Aggiorna password", exact: true }).click();
    await expect(other.locator(".recovery-card")).toBeVisible();
    await page.context().setOffline(false);
    await page.getByRole("button", { name: "Sincronizza ora" }).click();
    await expect(page.getByRole("heading", { name: "Rinnova l’accesso" })).toBeVisible();
    await page.getByLabel("Password", { exact: false }).fill("quota-renew-password-123");
    await page.getByRole("button", { name: "Entra nel tuo spazio" }).click();
    await expect(page.locator(".entries")).toContainText("Bozza senza spazio locale");
    await page.getByRole("button", { name: "Sincronizza ora" }).click();
    await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  } finally {
    await otherContext.close();
  }
});

test("due schede: evita la sovrascrittura di una bozza locale altrui", async ({
  context,
  page,
}) => {
  await register(page);
  const other = await context.newPage();
  await other.goto("/");
  await expect(other.getByRole("button", { name: "Ho cucinato qualcosa" })).toBeEnabled();
  await context.setOffline(true);
  await record(page, "Bozza prima scheda");
  await other.getByLabel("Oppure un gesto tuo").fill("Bozza seconda scheda");
  await other.getByRole("button", { name: "Segna +1", exact: true }).click();
  await expect(
    other.getByRole("heading", { name: "Conserviamo la versione giusta." }),
  ).toBeVisible();
  const stored = await other.evaluate(() =>
    Object.entries(localStorage)
      .filter(([key]) => key.startsWith("blockrock.nexus.draft.v2."))
      .map(([, value]) => value),
  );
  expect(stored.join()).toContain("Bozza prima scheda");
  expect(stored.join()).not.toContain("Bozza seconda scheda");
  // Entrambe le versioni restano esportabili, nessuna scrittura sul server è partita.
  await context.setOffline(false);
  await page.getByRole("button", { name: "Sincronizza ora" }).click();
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  await other.getByRole("button", { name: "Carica server e scarta le modifiche locali" }).click();
  await expect(other.locator(".entries")).toContainText("Bozza prima scheda");
  await expect(other.locator(".entries")).not.toContainText("Bozza seconda scheda");
});

test("storage non disponibile: account e salvataggio sul server funzionano comunque", async ({
  page,
}) => {
  await page.addInitScript(() => {
    for (const method of ["getItem", "setItem", "removeItem"] as const) {
      Storage.prototype[method] = () => {
        throw new DOMException("Storage disabilitato", "SecurityError");
      };
    }
  });
  const account = await register(page);
  await expect(
    page.getByRole("status").filter({ hasText: "Il browser non permette" }),
  ).toBeVisible();
  await record(page, "Passo senza storage del browser");
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  await page.getByRole("button", { name: "Esci", exact: true }).click();
  await login(page, account.username);
  await expect(page.locator(".entries")).toContainText("Passo senza storage del browser");
});

test("il quadro scelto resta nella pagina e non viene inviato al server", async ({ page }) => {
  await register(page);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  const sent: string[] = [];
  page.on("request", (request) => {
    const body = request.postData();
    if (body?.includes("riservato-esempio-gateway")) sent.push(request.url());
  });
  const document = {
    format: "blockrock-gateway-v1", source: "Esempio", updatedAt: "2026-11-06T10:00:00Z",
    items: [{ title: "riservato-esempio-gateway", kind: "impegno", status: "previsto", note: "Rimborso atteso", amountCents: 20000 }],
  };
  await page.getByLabel("Scegli un file del quadro").setInputFiles({name: "quadro.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(document))});
  await expect(page.getByText("riservato-esempio-gateway")).toBeVisible();
  await expect(page.getByText(/Previsto.*200,00/)).toBeVisible();
  await page.getByLabel("Una nota per questa lettura").fill("Nota del prisma senza allegati");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(1);
  await page.getByRole("button", { name: "Sincronizza ora" }).click();
  await expect(page.getByText("riservato-esempio-gateway")).toBeVisible();
  expect(sent).toEqual([]);
  await page.getByRole("button", { name: "Oggi", exact: true }).click();
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.getByText("riservato-esempio-gateway")).toHaveCount(0);
});

test("il prisma consente di esplorare più aree senza inventare valutazioni", async ({ page }) => {
  await register(page);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Il tuo prisma" })).toBeVisible();
  await page.getByRole("button", { name: /Le tue risorse/ }).click();
  await page.getByRole("button", { name: "Sotto pressione", exact: true }).click();
  await expect(page.getByRole("button", { name: /Le tue risorse/ })).toContainText("Sotto pressione");
  await expect(page.locator(".prism-visual circle[stroke-dasharray='5 4']")).toHaveCount(1);
  await page.getByRole("button", { name: /Ciò che ami/ }).click();
  await page.getByRole("button", { name: "Trova spazio", exact: true }).click();
  await expect(page.getByRole("button", { name: /Ciò che ami/ })).toContainText("Trova spazio");
  await expect(page.getByRole("button", { name: /Le tue risorse/ })).toContainText("Sotto pressione");
  await page.getByLabel("Una nota per questa lettura").fill("Una lettura di prova, scelta da me");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(1);
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  await page.screenshot({path: "/tmp/blockrock-prisma-desktop.png", fullPage: true});
  await page.setViewportSize({ width: 390, height: 844 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.screenshot({path: "/tmp/blockrock-prisma-mobile.png", fullPage: true});
  await page.reload();
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.getByRole("button", { name: /Le tue risorse/ })).toContainText("Sotto pressione");
  await expect(page.locator(".prism-history-entry")).toContainText("Una lettura di prova, scelta da me");
});

test("lo storico si consulta, si elimina con conferma e si ripristina dal backup", async ({ page }) => {
  await register(page);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.getByRole("button", { name: "Salva lettura", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: /Le tue risorse/ }).click();
  await page.getByRole("button", { name: "Sotto pressione", exact: true }).click();
  await page.getByLabel("Una nota per questa lettura").fill("Prima lettura sintetica");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(1);
  await expect(page.getByRole("button", { name: "Salva lettura", exact: true })).toBeEnabled();
  await page.getByRole("button", { name: "Trova spazio", exact: true }).click();
  await page.getByLabel("Una nota per questa lettura").fill("Seconda lettura sintetica");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(2);
  const first = page.locator(".prism-history-entry").filter({hasText: "Prima lettura sintetica"});
  await first.getByRole("button", { name: /Visualizza lettura/ }).click();
  await expect(page.locator(".prism-viewing")).toContainText("Prima lettura sintetica");
  await expect(page.getByRole("button", { name: /Le tue risorse/ })).toContainText("Sotto pressione");
  await expect(page.getByRole("button", { name: "Trova spazio", exact: true })).toBeDisabled();
  await page.getByRole("button", { name: "Torna alla nuova lettura", exact: true }).click();
  await expect(page.getByRole("button", { name: /Le tue risorse/ })).toContainText("Trova spazio");
  await dataPage(page);
  const backup = await exportData(page);
  expect(backup.journey.version).toBe(3);
  expect(backup.journey.prismHistory).toHaveLength(2);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await first.getByRole("button", { name: /Elimina lettura/ }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(2);
  await page.getByRole("button", { name: "Conferma eliminazione", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(1);
  await page.getByRole("button", { name: "Annulla ultima modifica", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(2);
  await first.getByRole("button", { name: /Elimina lettura/ }).click();
  await page.getByRole("button", { name: "Conferma eliminazione", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(1);
  await dataPage(page);
  await page.getByLabel("Scegli un backup Nexus").setInputFiles({name: "backup.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(backup))});
  await expect(page.locator(".import-preview")).toContainText("2 letture del prisma");
  await page.getByRole("button", { name: "Conferma ripristino", exact: true }).click();
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.locator(".prism-history-entry")).toHaveCount(2);
  await dataPage(page);
  await page.getByRole("button", { name: "Metti in pausa", exact: true }).click();
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await expect(page.getByRole("button", { name: "Salva lettura", exact: true })).toBeDisabled();
  await expect(page.locator(".prism-history-entry").first().getByRole("button", { name: /Visualizza lettura/ })).toBeEnabled();
});

test("letture offline e conflitti tra dispositivi conservano entrambe le versioni fino alla scelta", async ({ browser, page }) => {
  const account = await register(page);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  await page.getByLabel("Una nota per questa lettura").fill("Lettura iniziale");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  const context = await browser.newContext();
  const other = await context.newPage();
  try {
    await login(other, account.username);
    await other.getByRole("button", { name: "Il mio quadro", exact: true }).click();
    await expect(other.locator(".prism-history-entry")).toHaveCount(1);
    await page.context().setOffline(true);
    await page.getByLabel("Una nota per questa lettura").fill("Lettura senza rete");
    await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
    await expect(page.locator(".prism-history-entry")).toHaveCount(2);
    await expect(page.getByRole("alert")).toContainText("Servizio non raggiungibile");
    await other.getByLabel("Una nota per questa lettura").fill("Lettura altro dispositivo");
    await other.getByRole("button", { name: "Salva lettura", exact: true }).click();
    await expect(other.locator(".sync-bar")).toContainText("Sincronizzato");
    await page.context().setOffline(false);
    await page.getByRole("button", { name: "Sincronizza ora", exact: true }).click();
    await expect(page.locator(".conflict-card")).toBeVisible();
    await page.reload();
    await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
    await expect(page.locator(".prism-history-list")).toContainText("Lettura senza rete");
    await page.getByLabel("Voglio sostituire il percorso sul server").check();
    await page.getByRole("button", { name: "Sostituisci la versione sul server", exact: true }).click();
    await expect(page.locator(".conflict-card")).toHaveCount(0);
    await other.getByRole("button", { name: "Sincronizza ora", exact: true }).click();
    await expect(other.locator(".prism-history-list")).toContainText("Lettura senza rete");
    await expect(other.locator(".prism-history-list")).not.toContainText("Lettura altro dispositivo");
  } finally { await context.close(); }
});

test("gateway: categorie, lettura, revoca e indisponibilità senza inviare i dati al percorso", async ({ page }) => {
  const account = await register(page);
  expect(account.username).toBeTruthy();
  let granted: string[] = [];
  let fail = false;
  let reads = 0;
  const uploaded: string[] = [];
  page.on("request", request => { if (request.postData()?.includes("impegno-riservato-fixture")) uploaded.push(request.url()); });
  await page.route("**/api/gateway/**", async route => {
    const request = route.request();
    const path = new URL(request.url()).pathname;
    if (path.endsWith("/sources")) return route.fulfill({ json: {sources: [{id: "fixture-source", label: "Archivio di prova", categories: ["impegno", "spesa", "necessita"], grantedCategories: granted}]} });
    if (request.method() === "PUT") { granted = request.postDataJSON().categories; return route.fulfill({json: {categories: granted}}); }
    if (request.method() === "DELETE") { granted = []; return route.fulfill({json: {ok: true}}); }
    reads += 1;
    if (fail) return route.fulfill({status: 502, json: {detail: "Fonte non disponibile"}});
    if (!granted.length) return route.fulfill({status: 403, json: {detail: "Accesso revocato"}});
    return route.fulfill({json: {format: "blockrock-gateway-v1", source: "Archivio di prova", updatedAt: "2026-12-07T10:00:00Z", updatedAtLabel: "Archivio modificato", items: [{title: "impegno-riservato-fixture", kind: "impegno", status: "in_corso", note: "Pagamenti non verificati", amountCents: 4250, amountLabel: "Rata contrattuale indicata", documentedDate: "2026-12-01", dateLabel: "Prima rata indicata", reference: "contratto-di-prova.pdf"}]}});
  });
  await page.getByRole("button", {name: "Il mio quadro", exact: true}).click();
  await expect(page.getByRole("button", {name: "Collega fonte", exact: true})).toBeVisible();
  expect(reads).toBe(0);
  await expect(page.getByRole("button", {name: "Collega fonte", exact: true})).toBeDisabled();
  await page.getByLabel("Impegni e scadenze documentate", {exact: true}).check();
  await page.getByRole("button", {name: "Collega fonte", exact: true}).click();
  await expect(page.locator(".gateway-entry")).toContainText("impegno-riservato-fixture");
  expect(granted).toEqual(["impegno"]);
  await expect(page.locator(".gateway-entry")).toContainText("Rata contrattuale indicata: 42,50");
  await expect(page.locator(".gateway-entry")).toContainText("Prima rata indicata");
  await page.getByLabel("Una nota per questa lettura").fill("Una riflessione sintetica");
  await page.getByRole("button", {name: "Salva lettura", exact: true}).click();
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  expect(uploaded).toEqual([]);
  await page.setViewportSize({width: 390, height: 844});
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.locator(".gateway-source").screenshot({path: "/tmp/nexus-gateway-source-test.png"});
  fail = true;
  await page.getByRole("button", {name: "Aggiorna lettura", exact: true}).click();
  await expect(page.getByRole("alert")).toContainText("Fonte non disponibile");
  await expect(page.locator(".gateway-entry")).toHaveCount(0);
  await page.getByRole("button", {name: "Disconnetti fonte", exact: true}).click();
  await expect(page.getByRole("button", {name: "Collega fonte", exact: true})).toBeVisible();
  const previous = reads;
  await page.reload();
  await page.getByRole("button", {name: "Il mio quadro", exact: true}).click();
  await expect(page.getByRole("button", {name: "Collega fonte", exact: true})).toBeVisible();
  expect(reads).toBe(previous);
});

test("quadro: ricerca, filtri combinati, intervallo documentato e mobile restano nella pagina", async ({ page }) => {
  await register(page);
  await page.getByRole("button", { name: "Il mio quadro", exact: true }).click();
  const sent: string[] = [];
  page.on("request", (request) => {
    if (/officina|accordo-officina-esempio/.test(`${request.url()} ${request.postData() || ""}`)) sent.push(request.url());
  });
  const item = { title: "Anticipo officina", kind: "impegno", status: "previsto", note: "Rimborso da confermare", amountCents: 4250, documentedDate: "2026-12-10", dateLabel: "Data dell’accordo", reference: "accordo-officina-esempio.pdf" };
  const document = { format: "blockrock-gateway-v1", source: "Quadro sintetico", updatedAt: "2026-12-07T10:00:00Z", items: [
    item,
    { ...item, title: "Necessità casa", kind: "necessita", status: "in_corso", documentedDate: null, amountCents: null, reference: "" },
    { ...item, title: "Bolletta chiusa", kind: "spesa", status: "concluso", documentedDate: "2026-12-01", dateLabel: "Data del documento", reference: "bolletta-esempio.pdf" },
    { ...item, title: "Rata laboratorio", status: "in_corso", dateLabel: "Prima rata indicata", reference: "piano-esempio.pdf" },
  ] };
  const upload = () => page.getByLabel("Scegli un file del quadro").setInputFiles({ name: "quadro-sintetico.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(document)) });
  await upload();
  const entries = page.locator(".gateway-entry");
  const count = page.locator(".gateway-count");
  await expect(count).toHaveText("4 di 4 voci mostrate.");
  await expect(page.locator(".gateway-summary > div").filter({ hasText: "Con data documentata" }).locator("dd")).toHaveText("3");
  await page.getByLabel("Cerca nel quadro").fill("OFFICÌNA accordo-officina-esempio.pdf");
  await expect(entries).toHaveCount(1);
  await expect(entries).toContainText("Anticipo officina");
  await page.getByLabel("Categoria", { exact: true }).selectOption("spesa");
  await expect(page.getByText("Nessuna voce corrisponde ai filtri.", { exact: false })).toBeVisible();
  await page.getByRole("button", { name: "Azzera filtri", exact: true }).click();
  await page.getByLabel("Categoria", { exact: true }).selectOption("impegno");
  await page.getByLabel("Stato dichiarato").selectOption("in_corso");
  await expect(entries).toHaveCount(1);
  await expect(entries).toContainText("Prima rata indicata");
  await page.getByRole("button", { name: "Azzera filtri", exact: true }).click();
  await page.getByLabel("Presenza della data").selectOption("missing");
  await expect(entries).toHaveCount(1);
  await expect(entries).toContainText("Data non documentata");
  await page.getByRole("button", { name: "Azzera filtri", exact: true }).click();
  await page.getByLabel("Ordina le voci").selectOption("date-asc");
  await expect(entries.first()).toContainText("Bolletta chiusa");
  await expect(entries.last()).toContainText("Necessità casa");
  await page.getByLabel("Ordina le voci").selectOption("date-desc");
  await expect(entries.first()).toContainText("Anticipo officina");
  await expect(entries.last()).toContainText("Necessità casa");
  await page.getByLabel("Data documentata: dal").fill("2026-12-10");
  await page.getByLabel("Data documentata: al").fill("2026-12-10");
  await expect(count).toHaveText("2 di 4 voci mostrate.");
  await page.getByLabel("Data documentata: al").fill("2026-12-01");
  await expect(page.getByRole("alert")).toContainText("La data iniziale");
  await expect(entries).toHaveCount(0);
  await page.getByRole("button", { name: "Azzera filtri", exact: true }).click();
  await page.setViewportSize({ width: 360, height: 800 });
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.locator(".gateway-browser").screenshot({ path: "/tmp/nexus-gateway-filters-test.png" });
  await page.getByLabel("Cerca nel quadro").fill("officina");
  await page.getByLabel("Una nota per questa lettura").fill("Riflessione sintetica del quadro");
  await page.getByRole("button", { name: "Salva lettura", exact: true }).click();
  await expect(page.locator(".sync-bar")).toContainText("Sincronizzato");
  expect(sent).toEqual([]);
  await page.getByRole("button", { name: "Chiudi il quadro", exact: true }).click();
  await upload();
  await expect(page.getByLabel("Cerca nel quadro")).toHaveValue("");
  await expect(count).toHaveText("4 di 4 voci mostrate.");
});
