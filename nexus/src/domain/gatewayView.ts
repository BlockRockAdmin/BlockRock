import type { GatewayItem, GatewayKind } from "./gateway";

export const gatewayKinds = { impegno: "Impegno", spesa: "Spesa", necessita: "Necessità" };
export const gatewayStates = { previsto: "Previsto", in_corso: "In corso", concluso: "Concluso" };
export type GatewayFilters = {
  query: string;
  kind: GatewayKind | "all";
  status: GatewayItem["status"] | "all";
  dates: "all" | "present" | "missing";
  from: string;
  to: string;
  order: "source" | "date-asc" | "date-desc";
};

export function emptyGatewayFilters(): GatewayFilters {
  return { query: "", kind: "all", status: "all", dates: "all", from: "", to: "", order: "source" };
}

function fold(value: string) {
  return value.normalize("NFD").replace(/\p{M}/gu, "").toLocaleLowerCase("it-IT");
}

// Operates only on the already authorized snapshot. Dates retain their declared meaning.
export function selectGatewayItems(items: readonly GatewayItem[], filters: GatewayFilters) {
  if (filters.from && filters.to && filters.from > filters.to) return [];
  const terms = fold(filters.query).split(/\s+/).filter(Boolean);
  const selected = items.map((item, index) => ({ item, index })).filter(({ item }) => {
    if (filters.kind !== "all" && item.kind !== filters.kind) return false;
    if (filters.status !== "all" && item.status !== filters.status) return false;
    const date = item.documentedDate;
    if (filters.dates === "present" && !date || filters.dates === "missing" && date) return false;
    if (filters.from && (!date || date < filters.from)) return false;
    if (filters.to && (!date || date > filters.to)) return false;
    const text = fold([item.title, item.note, item.reference, item.dateLabel, gatewayKinds[item.kind], gatewayStates[item.status]].join(" "));
    return terms.every((term) => text.includes(term));
  });
  if (filters.order !== "source") selected.sort((a, b) => {
    const left = a.item.documentedDate;
    const right = b.item.documentedDate;
    // Unknown dates always come last, in either direction. Ties keep source order.
    if (!left) return right ? 1 : a.index - b.index;
    if (!right) return -1;
    const direction = filters.order === "date-asc" ? 1 : -1;
    return (left < right ? -1 : left > right ? 1 : 0) * direction || a.index - b.index;
  });
  return selected;
}
