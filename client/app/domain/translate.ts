/** The screen's words for a key, as the domain's functions are handed them. */
export type Translate = (key: string, params?: Record<string, unknown>) => string;
