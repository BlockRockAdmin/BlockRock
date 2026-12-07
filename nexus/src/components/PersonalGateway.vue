<script setup lang="ts">
import { onMounted, ref } from "vue";
import IkigaiPrism from "./IkigaiPrism.vue";
import { parseGateway } from "../domain/gateway";
import type { GatewayClient, GatewayKind, GatewaySnapshot, GatewaySourceInfo } from "../domain/gateway";
import type { Journey } from "../domain/journey";

const props = defineProps<{
  journey: Journey;
  canEdit: boolean;
  change: (update: (value: Journey) => void, announcement: string) => Promise<void>;
  gateway: GatewayClient;
}>();
const snapshot = ref<GatewaySnapshot | null>(null);
const snapshotSource = ref("");
const sources = ref<GatewaySourceInfo[]>([]);
const selections = ref<Record<string, GatewayKind[]>>({});
const error = ref("");
const notice = ref("");
const busy = ref(false);
const kind = { impegno: "Impegno", spesa: "Spesa", necessita: "Necessità" };
const categories = { impegno: "Impegni e scadenze documentate", spesa: "Spese", necessita: "Necessità" };
const status = { previsto: "Previsto", in_corso: "In corso", concluso: "Concluso" };
const money = new Intl.NumberFormat("it-IT", { style: "currency", currency: "EUR" });
const date = (value: string) => new Intl.DateTimeFormat("it-IT", { dateStyle: "medium", timeStyle: "short" }).format(new Date(value));
const calendarDate = (value: string) => new Intl.DateTimeFormat("it-IT", { dateStyle: "medium", timeZone: "UTC" }).format(new Date(value));
function failure(reason: unknown) { error.value = reason instanceof Error ? reason.message : "Fonte non raggiungibile. Riprova più tardi."; }
async function read(source: GatewaySourceInfo) {
  busy.value = true;
  error.value = "";
  notice.value = "";
  snapshot.value = null;
  try {
    snapshot.value = parseGateway(JSON.stringify(await props.gateway.read(source.id)));
    snapshotSource.value = source.id;
    notice.value = "Lettura completata. I documenti originali non sono stati modificati.";
  } catch (reason) { failure(reason); }
  finally { busy.value = false; }
}
async function connect(source: GatewaySourceInfo) {
  busy.value = true;
  error.value = "";
  try {
    const selected = [...selections.value[source.id]];
    await props.gateway.allow(source.id, selected);
    source.grantedCategories = selected;
    await read(source);
  } catch (reason) { failure(reason); }
  finally { busy.value = false; }
}
async function disconnect(source: GatewaySourceInfo) {
  busy.value = true;
  error.value = "";
  try {
    await props.gateway.revoke(source.id);
    source.grantedCategories = [];
    if (snapshotSource.value === source.id) { snapshot.value = null; snapshotSource.value = ""; }
    notice.value = "Accesso revocato. La fonte non verrà letta finché non la colleghi di nuovo.";
  } catch (reason) { failure(reason); }
  finally { busy.value = false; }
}
onMounted(async () => {
  busy.value = true;
  try {
    sources.value = (await props.gateway.sources()).sources;
    for (const source of sources.value) selections.value[source.id] = [...source.grantedCategories];
    const active = sources.value.find((source) => source.grantedCategories.length);
    if (active) await read(active);
  } catch (reason) { failure(reason); }
  finally { busy.value = false; }
});
async function choose(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  busy.value = true;
  error.value = "";
  notice.value = "";
  snapshot.value = null;
  snapshotSource.value = "";
  try {
    if (file.size > 1_000_000) throw new Error("Il file supera 1 MB.");
    snapshot.value = parseGateway(await file.text());
  } catch (reason) { failure(reason); }
  finally { input.value = ""; busy.value = false; }
}
</script>

<template>
  <IkigaiPrism :journey="journey" :can-edit="canEdit" :change="change" />
  <section class="card" aria-labelledby="gateway-title">
    <p class="eyebrow">Il tuo quadro</p>
    <h1 id="gateway-title">Impegni, spese e necessità</h1>
    <p>Un gateway personale, come gateway, organizza i tuoi documenti su NAS o PC. Qui puoi leggere le sole fonti assegnate al tuo account e scegliere quali categorie consentire.</p>
    <div v-if="sources.length" class="gateway-sources">
      <article v-for="source in sources" :key="source.id" class="gateway-source">
        <div class="card-heading"><h2>{{ source.label }}</h2><span class="hint">{{ source.grantedCategories.length ? 'Accesso consentito' : 'Da collegare' }}</span></div>
        <fieldset :disabled="busy || !canEdit"><legend>Categorie da leggere</legend>
          <label v-for="category in source.categories" :key="category" class="radio-label"><input v-model="selections[source.id]" type="checkbox" :value="category" />{{ categories[category] }}</label>
        </fieldset>
        <div class="button-row">
          <button :disabled="busy || !canEdit || !selections[source.id]?.length" @click="connect(source)">{{ source.grantedCategories.length ? 'Applica categorie e leggi' : 'Collega fonte' }}</button>
          <template v-if="source.grantedCategories.length"><button :disabled="busy" @click="read(source)">Aggiorna lettura</button><button :disabled="busy || !canEdit" @click="disconnect(source)">Disconnetti fonte</button></template>
        </div>
      </article>
    </div>
    <p v-else-if="!busy">Nessuna fonte collegabile è stata configurata per questo account. Puoi comunque aprire un file del quadro qui sotto.</p>
    <p v-if="busy" role="status">Lettura in corso…</p>
    <p v-if="error" class="error-box" role="alert">{{ error }}</p>
    <p v-if="notice" class="notice-box" role="status">{{ notice }}</p>
    <details class="gateway-file"><summary>Apri un file del quadro da questo dispositivo</summary><p>Il file viene letto solo dal browser e non viene inviato al servizio. Per riaprirlo dopo una ricarica dovrai selezionarlo di nuovo.</p><label>Scegli un file del quadro<input type="file" accept="application/json,.json" :disabled="busy" @change="choose" /></label></details>
    <p class="hint">I dati letti dalle fonti attraversano il servizio Nexus nella tua rete privata. Restano temporanei nella vista: salvare il prisma non allega questi dati al percorso. L’amministratore dei dispositivi può accedervi.</p>
    <template v-if="snapshot">
      <div class="gateway-result"><p role="status">Fonte dichiarata: <strong>{{ snapshot.source }}</strong> · {{ snapshot.updatedAtLabel }}: {{ date(snapshot.updatedAt) }}. Verifica che i dati siano ancora attuali.</p>
      <button @click="snapshot = null; snapshotSource = ''">Chiudi il quadro</button>
      <p v-if="!snapshot.items.length">Nessuna voce nelle categorie consentite.</p>
      <article v-for="(item, index) in snapshot.items" :key="index" class="gateway-entry">
        <h2>{{ item.title }}</h2>
        <p>{{ kind[item.kind] }} · {{ status[item.status] }}<template v-if="item.amountCents !== null"> · {{ item.amountLabel }}: {{ money.format(item.amountCents / 100) }}</template></p>
        <p v-if="item.documentedDate">{{ item.dateLabel }}: {{ calendarDate(item.documentedDate) }}</p>
        <p v-if="item.reference">Documento di riferimento: {{ item.reference }}</p>
        <p v-if="item.note">{{ item.note }}</p>
      </article></div>
    </template>
  </section>
</template>
