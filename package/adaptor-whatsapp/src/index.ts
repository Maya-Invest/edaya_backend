import type { OtpMessage, OtpPhonePort } from "@edaya/account";
import type { BusinessMessage, BusinessPhonePort, DeliveryLocale, EventNotificationTemplateKey, InvitationMessage, InvitationPhonePort, SubmissionResult } from "@edaya/core";
import { EVENT_NOTIFICATION_TEMPLATE_KEYS, NOTIFICATION_TEMPLATE_VARIABLES } from "@edaya/core";

export interface Template { name: string; language: string }
export type LocalizedTemplate = Record<DeliveryLocale, Template>;
export interface SchoolTemplate extends Template { parameters: readonly string[]; buttonBaseUrl?: string }
export type BusinessTemplates = Record<EventNotificationTemplateKey, Record<DeliveryLocale, SchoolTemplate>>;
export type InvitationTemplates = Record<DeliveryLocale, SchoolTemplate>;
export interface WhatsAppConnection { token: string; phoneId: string; version: string }
interface Component { type: "body" | "button"; sub_type?: "url"; index?: "0"; parameters: { type: "text"; text: string }[] }

export function validateSchoolTemplates(catalog: Record<string, Record<DeliveryLocale, SchoolTemplate>>, purpose: "business" | "invitation"): void {
  for (const key of purpose === "business" ? EVENT_NOTIFICATION_TEMPLATE_KEYS : ["account_invitation"] as const) {
    for (const locale of ["fr", "en"] as const) {
      const template = catalog[key]?.[locale];
      const allowed: readonly string[] = NOTIFICATION_TEMPLATE_VARIABLES[key];
      if (!template || !/^[a-z0-9_]+$/.test(template.name) || !new RegExp(`^${locale}(?:_[A-Z]{2})?$`).test(template.language) || !Array.isArray(template.parameters) || !template.parameters.every(parameter => allowed.includes(parameter)))
        throw new Error(`Invalid WhatsApp template ${key}/${locale}`);
      if (purpose === "business" && template.buttonBaseUrl !== undefined)
        throw new Error(`Invalid WhatsApp business parameters for ${key}/${locale}`);
      if (purpose === "invitation" && (template.parameters.join(",") !== "inviteeName,schoolName,expiresAt" || typeof template.buttonBaseUrl !== "string" || !/^https?:\/\/.+\/invite\/?$/.test(template.buttonBaseUrl)))
        throw new Error(`Invalid WhatsApp invitation parameters for ${key}/${locale}`);
    }
  }
}

const text = (value: string): Component["parameters"][number] => ({ type: "text" as const, text: value });
function body(parameters: readonly string[], values: Readonly<Record<string, string>>): Component[] | undefined {
  if (parameters.some(key => typeof values[key] !== "string" || !values[key].trim()))
    return undefined;
  return parameters.length ? [{ type: "body", parameters: parameters.map(key => text(values[key]!)) }] : [];
}
const button = (value: string): Component => ({ type: "button", sub_type: "url", index: "0", parameters: [text(value)] });

export class WhatsAppClient {
  constructor(private readonly connection: WhatsAppConnection, private readonly request: (url: string, init: RequestInit) => Promise<Response> = fetch) {}
  async submit(to: string, reference: string, template: Template, components: Component[]): Promise<SubmissionResult> {
    const { token, phoneId, version } = this.connection;
    try {
      const response = await this.request(`https://graph.facebook.com/${version}/${phoneId}/messages`, {
        method: "POST",
        signal: AbortSignal.timeout(10000),
        headers: { "authorization": `Bearer ${token}`, "content-type": "application/json" },
        body: JSON.stringify({ messaging_product: "whatsapp", to: to.slice(1), type: "template", biz_opaque_callback_data: reference, template: { name: template.name, language: { code: template.language }, components } }),
      });
      if (!response.ok)
        return response.status >= 500 ? { status: "uncertain" } : { status: "rejected", reason: "WHATSAPP_REJECTED", retryable: false };
      const payload = await response.json() as { messages?: { id?: string }[] };
      const id = payload.messages?.[0]?.id;
      return typeof id === "string" && id.trim() ? { status: "accepted", providerMessageId: id } : { status: "uncertain" };
    }
    catch { return { status: "uncertain" }; }
  }
}
class WhatsAppPhone {
  constructor(protected readonly client: WhatsAppClient) {}
  supports(phone: string): boolean { return /^\+[1-9]\d{6,14}$/.test(phone); }
}
export class WhatsAppOtpPhone extends WhatsAppPhone implements OtpPhonePort {
  constructor(client: WhatsAppClient, private readonly templates: LocalizedTemplate) { super(client); }
  sendOtpPhone(message: OtpMessage): Promise<SubmissionResult> {
    return this.client.submit(message.destination, message.attemptId, this.templates[message.locale], [{ type: "body", parameters: [text(message.code)] }, button(message.code)]);
  }
}
export class WhatsAppInvitationPhone extends WhatsAppPhone implements InvitationPhonePort {
  constructor(client: WhatsAppClient, private readonly templates: InvitationTemplates) {
    super(client);
    validateSchoolTemplates({ account_invitation: templates }, "invitation");
  }

  async sendInvitationPhone(message: InvitationMessage): Promise<SubmissionResult> {
    const template = this.templates[message.locale];
    const components = body(template.parameters, { ...message });
    if (!components || !message.invitationToken.trim())
      return { status: "rejected", reason: "WHATSAPP_TEMPLATE_VARIABLE_MISSING", retryable: false };
    return this.client.submit(message.destination, message.attemptId, template, [...components, button(`${message.actorKind}/${encodeURIComponent(message.invitationToken)}`)]);
  }
}
export class WhatsAppBusinessPhone extends WhatsAppPhone implements BusinessPhonePort {
  constructor(client: WhatsAppClient, private readonly templates: BusinessTemplates) {
    super(client);
    validateSchoolTemplates(templates, "business");
  }

  async sendBusinessPhone(message: BusinessMessage): Promise<SubmissionResult> {
    const event = EVENT_NOTIFICATION_TEMPLATE_KEYS.find(key => key === message.eventKey);
    const template = event && this.templates[event][message.locale];
    const components = template && body(template.parameters, message.variables);
    if (!template || !components)
      return { status: "rejected", reason: "WHATSAPP_TEMPLATE_UNAVAILABLE", retryable: false };
    return this.client.submit(message.destination, message.attemptId, template, components);
  }
}
