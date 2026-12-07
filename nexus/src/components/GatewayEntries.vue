<script setup lang="ts">
import { computed, reactive, useId } from "vue";
import type { GatewayItem } from "../domain/gateway";
import { emptyGatewayFilters, gatewayKinds, gatewayStates, selectGatewayItems } from "../domain/gatewayView";

const props = defineProps<{ items: GatewayItem[] }>();
const filters = reactive(emptyGatewayFilters());
const visible = computed(() => selectGatewayItems(props.items, filters));
const dated = computed(() => props.items.filter((item) => item.documentedDate !== null).length);
const invalidPeriod = computed(() => !!(filters.from && filters.to && filters.from > filters.to));
const filtered = computed(() => Object.entries(emptyGatewayFilters()).some(([key, value]) => filters[key as keyof typeof filters] !== value));
const id = useId();
const money = new Intl.NumberFormat("it-IT", { style: "currency", currency: "EUR" });
const calendarDate = (value: string) => new Intl.DateTimeFormat("it-IT", { dateStyle: "medium", timeZone: "UTC" }).format(new Date(value));
function reset() { Object.assign(filters, emptyGatewayFilters()); }
</script>

<template>
  <section class="gateway-browser" :aria-labelledby="`${id}-title`">
    <h2 :id="`${id}-title`">Esplora il quadro</h2>
    <dl class="gateway-summary">
      <div><dt>Voci nel quadro</dt><dd>{{ items.length }}</dd></div>
      <div><dt>Con data documentata</dt><dd>{{ dated }}</dd></div>
      <div><dt>Senza data documentata</dt><dd>{{ items.length - dated }}</dd></div>
    </dl>
    <p class="hint">Le date mantengono il significato indicato dalla fonte. Una prima rata non identifica la prossima scadenza; una voce senza data richiede verifica.</p>
    <form v-if="items.length" role="search" aria-label="Filtra il quadro" @submit.prevent>
      <label>Cerca nel quadro<input v-model="filters.query" type="search" maxlength="160" placeholder="Titolo, nota o documento" autocomplete="off" /></label>
      <div class="gateway-filters">
        <div><label :for="`${id}-kind`">Categoria</label><select :id="`${id}-kind`" v-model="filters.kind"><option value="all">Tutte le categorie</option><option v-for="(label, value) in gatewayKinds" :key="value" :value="value">{{ label }}</option></select></div>
        <div><label :for="`${id}-status`">Stato dichiarato</label><select :id="`${id}-status`" v-model="filters.status"><option value="all">Tutti gli stati</option><option v-for="(label, value) in gatewayStates" :key="value" :value="value">{{ label }}</option></select></div>
        <div><label :for="`${id}-dates`">Presenza della data</label><select :id="`${id}-dates`" v-model="filters.dates"><option value="all">Tutte le voci</option><option value="present">Con data documentata</option><option value="missing">Senza data documentata</option></select></div>
        <div><label :for="`${id}-order`">Ordina le voci</label><select :id="`${id}-order`" v-model="filters.order"><option value="source">Ordine della fonte</option><option value="date-asc">Data documentata crescente</option><option value="date-desc">Data documentata decrescente</option></select></div>
        <label>Data documentata: dal<input v-model="filters.from" type="date" min="0001-01-01" max="9999-12-31" :aria-invalid="invalidPeriod || undefined" :aria-describedby="invalidPeriod ? `${id}-period` : undefined" /></label>
        <label>Data documentata: al<input v-model="filters.to" type="date" min="0001-01-01" max="9999-12-31" :aria-invalid="invalidPeriod || undefined" :aria-describedby="invalidPeriod ? `${id}-period` : undefined" /></label>
      </div>
      <p v-if="invalidPeriod" :id="`${id}-period`" class="error-box" role="alert">La data iniziale deve precedere o coincidere con quella finale.</p>
      <p v-else-if="filters.from || filters.to" class="hint">L’intervallo include gli estremi e considera solo le voci con una data documentata.</p>
      <div class="button-row"><button type="button" :disabled="!filtered" @click="reset">Azzera filtri</button></div>
    </form>
    <p class="gateway-count" role="status" aria-live="polite">{{ visible.length }} di {{ items.length }} voci mostrate.</p>
    <p v-if="!items.length">Nessuna voce nelle categorie consentite.</p>
    <p v-else-if="!visible.length && !invalidPeriod">Nessuna voce corrisponde ai filtri. Prova a modificarli o ad azzerarli.</p>
    <article v-for="{ item, index } in visible" :key="index" class="gateway-entry">
      <h3>{{ item.title }}</h3>
      <p>{{ gatewayKinds[item.kind] }} · {{ gatewayStates[item.status] }}<template v-if="item.amountCents !== null"> · {{ item.amountLabel }}: {{ money.format(item.amountCents / 100) }}</template></p>
      <p v-if="item.documentedDate" class="gateway-documented-date">{{ item.dateLabel }}: <time :datetime="item.documentedDate">{{ calendarDate(item.documentedDate) }}</time></p>
      <p v-else class="gateway-missing-date">Data non documentata · Da verificare nella fonte</p>
      <p v-if="item.reference">Documento di riferimento: {{ item.reference }}</p>
      <p v-if="item.note">{{ item.note }}</p>
    </article>
  </section>
</template>
