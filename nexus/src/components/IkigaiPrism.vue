<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { emptyPrismValues, makeId, maxPrismEntries } from "../domain/journey";
import type { Journey, PrismArea, PrismFeeling, PrismValues } from "../domain/journey";

const props = defineProps<{
  journey: Journey;
  canEdit: boolean;
  change: (update: (value: Journey) => void, announcement: string) => Promise<void>;
}>();
const areas: { id: PrismArea; name: string; hint: string; color: string; cx: number; cy: number }[] = [
  { id: "amore", name: "Ciò che ami", hint: "Interessi, piaceri e ciò che ti fa sentire vivo.", color: "#ff486a", cx: 170, cy: 116 },
  { id: "capacita", name: "Le tue capacità", hint: "Ciò che sai fare e ciò che desideri imparare.", color: "#62f3a6", cx: 224, cy: 169 },
  { id: "mondo", name: "Il mondo intorno", hint: "Relazioni, bisogni e contributo agli altri.", color: "#2ac984", cx: 170, cy: 222 },
  { id: "risorse", name: "Le tue risorse", hint: "Sostentamento, lavoro e spazio economico.", color: "#d63357", cx: 116, cy: 169 },
];
const selected = ref<PrismArea>("amore");
const draftValues = reactive<PrismValues>(emptyPrismValues());
const draftNote = ref("");
const draftTouched = ref(false);
const viewedId = ref("");
const deleteId = ref("");
const visibleCount = ref(10);
const saving = ref(false);
const history = computed(() => [...props.journey.prismHistory].sort((a, b) => Date.parse(b.createdAt) - Date.parse(a.createdAt) || a.id.localeCompare(b.id)));
const viewed = computed(() => props.journey.prismHistory.find((entry) => entry.id === viewedId.value));
const values = computed(() => viewed.value?.values ?? draftValues);
const canSave = computed(() => props.canEdit && !props.journey.paused && !viewed.value && !saving.value && history.value.length < maxPrismEntries && (Object.values(draftValues).some((feeling) => feeling !== "non_definito") || !!draftNote.value.trim()));
const labels: Record<PrismFeeling, string> = { non_definito: "Da esplorare", equilibrio: "Trova spazio", pressione: "Sotto pressione" };
const current = computed(() => areas.find((area) => area.id === selected.value)!);
const formatDate = (value: string) => new Intl.DateTimeFormat("it-IT", { dateStyle: "medium", timeStyle: "short" }).format(new Date(value));
watch(() => history.value[0], (latest) => {
  if (!draftTouched.value) Object.assign(draftValues, latest?.values ?? emptyPrismValues());
}, { immediate: true });
function setFeeling(feeling: PrismFeeling) {
  if (!props.canEdit || props.journey.paused || viewed.value) return;
  draftValues[selected.value] = feeling;
  draftTouched.value = true;
}
async function save() {
  if (!canSave.value) return;
  saving.value = true;
  const entry = { id: makeId(), createdAt: new Date().toISOString(), values: { ...draftValues }, note: draftNote.value.trim() };
  try {
    await props.change((journey) => journey.prismHistory.push(entry), "Lettura del prisma aggiunta al percorso. Puoi annullare l’ultima modifica.");
    if (props.journey.prismHistory.some((item) => item.id === entry.id)) {
      draftNote.value = "";
      draftTouched.value = false;
    }
  } finally { saving.value = false; }
}
async function remove(id: string) {
  if (!props.canEdit) return;
  await props.change((journey) => { journey.prismHistory = journey.prismHistory.filter((entry) => entry.id !== id); }, "Lettura rimossa dal percorso. Puoi annullare l’ultima modifica.");
  deleteId.value = "";
  if (!props.journey.prismHistory.some((entry) => entry.id === id) && viewedId.value === id) viewedId.value = "";
}
</script>

<template>
  <section class="prism" aria-labelledby="prism-title">
    <div class="prism-intro">
      <div><p class="prism-kicker"><span></span> UN QUADRO CHE PARTE DA TE</p><h1 id="prism-title">Il tuo <em>prisma</em></h1>
      <p>La vita ha più dimensioni. Guardarle insieme può aiutarti a vedere dove trovi spazio e dove senti una resistenza.</p></div>
      <span class="prism-tag">ISPIRATO ALL’IKIGAI</span>
    </div>
    <div class="prism-layout">
      <div class="prism-visual">
        <p class="prism-visual-label">LE DIMENSIONI DEL TUO PERCORSO</p>
        <svg viewBox="0 0 340 340" role="img" aria-label="Quattro cerchi sovrapposti: ciò che ami, capacità, mondo intorno e risorse. Scegli un'area nelle schede accanto.">
          <circle cx="170" cy="169" r="153" fill="none" stroke="#38383d" stroke-dasharray="2 7" />
          <circle v-for="area in areas" :key="area.id" :cx="area.cx" :cy="area.cy" r="82" :fill="area.color" :fill-opacity="selected === area.id ? .27 : .12" :stroke="values[area.id] === 'pressione' ? '#ff6683' : values[area.id] === 'equilibrio' ? '#50efa0' : area.color" :stroke-dasharray="values[area.id] === 'pressione' ? '5 4' : undefined" :stroke-opacity="selected === area.id || values[area.id] !== 'non_definito' ? .95 : .5" :stroke-width="values[area.id] === 'non_definito' ? 1.3 : 2.5" />
          <circle cx="170" cy="169" r="31" fill="#101112" stroke="#b1d1dc" stroke-opacity=".65" />
          <path d="M170 151v36M152 169h36M158 157l24 24M182 157l-24 24" stroke="#c3dce0" stroke-width="1" opacity=".65" />
          <circle cx="170" cy="169" r="4" fill="#e1f1ec" />
          <text x="170" y="62" text-anchor="middle">AMORE</text><text x="284" y="172" text-anchor="middle">CAPACITÀ</text><text x="170" y="284" text-anchor="middle">MONDO</text><text x="56" y="172" text-anchor="middle">RISORSE</text>
        </svg>
        <p class="prism-visual-foot">Al centro ci sei tu, non un punteggio.</p>
        <p class="prism-key">Linea tratteggiata: sotto pressione · Linea continua marcata: trova spazio</p>
      </div>
      <div class="prism-content">
        <div class="prism-content-heading"><div><p class="prism-small">ESPLORA IL TUO EQUILIBRIO</p><h2>Da dove vuoi guardare?</h2></div><span>01 — 04</span></div>
        <p class="prism-description">Scegli un’area e descrivi come la senti oggi. Puoi dare spazio a una parte anche quando un’altra è sotto pressione.</p>
        <div class="prism-areas" role="group" aria-label="Aree del prisma">
          <button v-for="(area, index) in areas" :key="area.id" type="button" class="prism-area" :class="{ active: selected === area.id }" :aria-pressed="selected === area.id" @click="selected = area.id">
            <span class="area-icon" :style="{ color: area.color }" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">
                <path v-if="area.id === 'amore'" d="M20.8 4.8a5.5 5.5 0 0 0-7.8 0L12 5.9l-1.1-1.1a5.5 5.5 0 0 0-7.8 7.8L12 21l8.8-8.4a5.5 5.5 0 0 0 0-7.8Z" />
                <path v-else-if="area.id === 'capacita'" d="M12 2l1.8 6.2L20 10l-6.2 1.8L12 18l-1.8-6.2L4 10l6.2-1.8L12 2Zm6 12 .9 3.1L22 18l-3.1.9L18 22l-.9-3.1L14 18l3.1-.9L18 14Z" />
                <path v-else-if="area.id === 'mondo'" d="M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0ZM3 12h18M12 3c2.4 2.5 3.5 5.5 3.5 9s-1.1 6.5-3.5 9c-2.4-2.5-3.5-5.5-3.5-9S9.6 5.5 12 3Z" />
                <path v-else d="M4 7h16a1 1 0 0 1 1 1v11H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h13M21 11h-5a2 2 0 0 0 0 4h5M16 13h.01" />
              </svg>
            </span><span class="area-label"><strong>{{ area.name }}</strong><small>{{ labels[values[area.id]] }}</small></span><span class="area-number">0{{ index + 1 }}</span>
          </button>
        </div>
        <div v-if="viewed" class="prism-viewing" role="status">
          <strong>Lettura del {{ formatDate(viewed.createdAt) }}</strong>
          <p v-if="viewed.note" class="prism-saved-note">{{ viewed.note }}</p>
          <button type="button" @click="viewedId = ''">Torna alla nuova lettura</button>
        </div>
        <div class="prism-reflection">
          <div><p class="prism-small">{{ current.name.toUpperCase() }}</p><p>{{ current.hint }}</p></div>
          <fieldset :disabled="!canEdit || journey.paused || !!viewed"><legend>{{ viewed ? 'Valutazione salvata' : 'Come la senti oggi?' }}</legend><div class="prism-choices"><button v-for="choice in (['non_definito', 'equilibrio', 'pressione'] as PrismFeeling[])" :key="choice" type="button" :aria-pressed="values[selected] === choice" @click="setFeeling(choice)">{{ labels[choice] }}</button></div></fieldset>
        </div>
        <form v-if="!viewed" class="prism-save form-stack" @submit.prevent="save">
          <label>Una nota per questa lettura <span class="hint">Facoltativa, fino a 500 caratteri.</span><textarea v-model="draftNote" rows="2" maxlength="500" :disabled="!canEdit || journey.paused" placeholder="Che cosa ha inciso sul tuo equilibrio?" @input="draftTouched = true"></textarea></label>
          <button type="submit" class="primary" :disabled="!canSave">{{ saving ? 'Salvataggio…' : 'Salva lettura' }}</button>
          <p v-if="journey.paused" class="prism-note">Il percorso è in pausa. Puoi consultare lo storico e riprendere quando vuoi.</p>
          <p v-if="history.length >= maxPrismEntries" class="prism-note" role="status">Hai raggiunto {{ maxPrismEntries }} letture. Puoi esportare il percorso e rimuovere le letture che non vuoi più conservare.</p>
        </form>
        <p class="prism-note">Con «Salva lettura» conservi le scelte nel tuo account Nexus. Le modifiche non salvate restano in questa pagina. Nessun valore è calcolato automaticamente.</p>
      </div>
    </div>
    <section class="prism-history" aria-labelledby="prism-history-title">
      <div class="card-heading"><div><p class="prism-small">IL PERCORSO NEL TEMPO</p><h2 id="prism-history-title">Storico del prisma</h2></div><span class="count">{{ history.length }}</span></div>
      <p v-if="!history.length" class="muted">Le letture che scegli di salvare appariranno qui. Puoi iniziare quando vuoi.</p>
      <ol v-else class="prism-history-list">
        <li v-for="entry in history.slice(0, visibleCount)" :key="entry.id" class="prism-history-entry">
          <time :datetime="entry.createdAt">{{ formatDate(entry.createdAt) }}</time>
          <ul class="prism-history-values"><li v-for="area in areas" :key="area.id" :class="entry.values[area.id]"><strong>{{ area.name }}</strong><span>{{ labels[entry.values[area.id]] }}</span></li></ul>
          <p v-if="entry.note" class="prism-saved-note">{{ entry.note }}</p>
          <div class="button-row">
            <button type="button" :aria-pressed="viewedId === entry.id" :aria-label="`Visualizza lettura del ${formatDate(entry.createdAt)}`" @click="viewedId = entry.id">Visualizza nel prisma</button>
            <button v-if="deleteId !== entry.id" type="button" :disabled="!canEdit" :aria-label="`Elimina lettura del ${formatDate(entry.createdAt)}`" @click="deleteId = entry.id">Elimina</button>
            <template v-else><span>Vuoi rimuovere questa lettura?</span><button type="button" class="danger" :disabled="!canEdit" @click="remove(entry.id)">Conferma eliminazione</button><button type="button" @click="deleteId = ''">Annulla eliminazione</button></template>
          </div>
        </li>
      </ol>
      <button v-if="history.length > visibleCount" type="button" @click="visibleCount += 10">Mostra altre letture</button>
      <p class="prism-note">Le letture e le note fanno parte del percorso: si sincronizzano con lo stesso servizio Nexus e sono incluse nelle esportazioni. Chi amministra il servizio e i suoi backup può leggerle.</p>
    </section>
  </section>
</template>
