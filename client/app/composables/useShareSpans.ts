import { computed } from "vue";
import { useI18n } from "vue-i18n";

import { SHARE_SPANS } from "../domain/share";

/** The spans a share link is offered for, each chosen by the reader's words. */
export function useShareSpans() {
  const { t } = useI18n();

  return computed(() => SHARE_SPANS.map((span) => ({ value: span.value, label: t(span.label) })));
}
