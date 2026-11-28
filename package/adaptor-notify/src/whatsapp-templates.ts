import type { WhatsAppTemplateRecord, WhatsAppTemplateStatus, WhatsAppTemplateStatusLookup } from "@edaya/core";
import type { NotifySql } from "./store/types";

interface Row { name: string; language: string; status: WhatsAppTemplateStatus; body_text: string | null; button_text: string | null }

function record(row: Row): WhatsAppTemplateRecord {
  return { name: row.name, language: row.language, status: row.status, ...(row.body_text ? { bodyText: row.body_text } : {}), ...(row.button_text ? { buttonText: row.button_text } : {}) };
}

/** Status from a webhook: keeps any approved text already stored. */
export async function recordWhatsAppTemplateStatus(sql: NotifySql, update: { name: string; language: string; status: WhatsAppTemplateStatus }): Promise<void> {
  await sql.execute(`INSERT INTO notify.whatsapp_template_status (name, language, status) VALUES ($1, $2, $3)
    ON CONFLICT (name, language) DO UPDATE SET status = excluded.status, updated_at = clock_timestamp()`, [update.name, update.language, update.status]);
}

/** Full catalog from Meta: replaces status and approved text for each listed variant. */
export async function replaceWhatsAppTemplateCatalog(sql: NotifySql, templates: readonly WhatsAppTemplateRecord[]): Promise<void> {
  for (const template of templates) {
    await sql.execute(`INSERT INTO notify.whatsapp_template_status (name, language, status, body_text, button_text) VALUES ($1, $2, $3, $4, $5)
      ON CONFLICT (name, language) DO UPDATE SET status = excluded.status, body_text = excluded.body_text, button_text = excluded.button_text, updated_at = clock_timestamp()`, [template.name, template.language, template.status, template.bodyText ?? null, template.buttonText ?? null]);
  }
}

export async function listWhatsAppTemplateStatuses(sql: NotifySql): Promise<WhatsAppTemplateRecord[]> {
  return (await sql.query<Row>("SELECT name, language, status, body_text, button_text FROM notify.whatsapp_template_status ORDER BY name, language")).map(record);
}

/** Cached lookup shared by sending and previews; a status change is visible within `ttlMs`. */
export function createWhatsAppTemplateStatusLookup(sql: () => Promise<NotifySql>, ttlMs = 60_000, now = Date.now): WhatsAppTemplateStatusLookup {
  let cache: { at: number; byKey: Map<string, WhatsAppTemplateRecord> } | undefined;
  return async (name, language) => {
    if (!cache || now() - cache.at > ttlMs)
      cache = { at: now(), byKey: new Map((await listWhatsAppTemplateStatuses(await sql())).map(template => [`${template.name}\0${template.language}`, template])) };
    return cache.byKey.get(`${name}\0${language}`);
  };
}
