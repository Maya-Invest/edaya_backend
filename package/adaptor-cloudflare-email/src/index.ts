import type { OtpEmailPort, OtpMessage } from "@edaya/account";
import type { AdapterPreview, BusinessEmailPort, BusinessMessage, EmailSendInput, EmailTransportPort, InvitationEmailPort, InvitationMessage, SubmissionResult } from "@edaya/core";

import { EmailSubmissionRejected } from "./transport";
import { invitationEmailInstructions, otpEmailCopy } from "@edaya/notification-templates";

export * from "./transport";
export * from "./local";

class EmailDelivery {
  constructor(private readonly transport: EmailTransportPort, private readonly from: { email: string; name?: string }) {}
  protected async submit(to: string, subject: string, html: string, idempotencyKey: string, text?: string, correlation?: EmailSendInput["correlation"]): Promise<SubmissionResult> {
    try {
      const result = await this.transport.send({ to, from: this.from, subject, html, text, idempotencyKey, correlation });
      return { status: "accepted", providerMessageId: result.providerMessageId };
    }
    catch (error) {
      return error instanceof EmailSubmissionRejected
        ? { status: "rejected", reason: "EMAIL_REJECTED", retryable: error.retryable }
        : { status: "uncertain" };
    }
  }
}
export class CloudflareOtpEmail extends EmailDelivery implements OtpEmailPort {
  sendOtpEmail(message: OtpMessage): Promise<SubmissionResult> {
    const code = message.code.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
    const { subject, validity } = otpEmailCopy(message.locale, { code: message.code, validityMinutes: message.validityMinutes });
    return this.submit(message.destination, subject, `<p>${code}</p><p>${validity}</p>`, message.attemptId, `${message.code}\n${validity}`);
  }
}
export class CloudflareInvitationEmail extends EmailDelivery implements InvitationEmailPort {
  private format(message: InvitationMessage): { subject: string; html: string; text: string; ctaLabel: string } {
    const escapeHtml = (value: string): string => value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll("\"", "&quot;");
    const safeUrl = escapeHtml(message.inviteUrl);
    const school = escapeHtml(message.schoolName);
    const { ctaLabel, expiryHtml: expiry, text: instructionText } = invitationEmailInstructions(message.locale, { inviteUrl: message.inviteUrl, expiresAt: message.expiresAt });
    const copy = message.body.replaceAll("{{inviteUrl}}", safeUrl);
    const html = `${copy}<p>${school} — <a href="${safeUrl}">${ctaLabel}</a> (${expiry})</p><p>${safeUrl}</p>`;
    return { subject: message.subject.replaceAll("{{inviteUrl}}", message.inviteUrl), html, text: `${message.schoolName} — ${instructionText}`, ctaLabel };
  }

  sendInvitationEmail(message: InvitationMessage): Promise<SubmissionResult> {
    const { subject, html, text } = this.format(message);
    return this.submit(message.destination, subject, html, message.attemptId, text);
  }

  async previewInvitationEmail(message: InvitationMessage): Promise<AdapterPreview> {
    const { subject, html, text, ctaLabel } = this.format(message);
    return { available: true, content: { subject, html, text, buttons: [{ label: ctaLabel, url: message.inviteUrl }] } };
  }
}
export class CloudflareBusinessEmail extends EmailDelivery implements BusinessEmailPort {
  sendBusinessEmail(message: BusinessMessage): Promise<SubmissionResult> { return this.submit(message.destination, message.subject, message.body, message.attemptId, message.plainText, message.correlation); }
  async previewBusinessEmail(message: BusinessMessage): Promise<AdapterPreview> { return { available: true, content: { subject: message.subject, html: message.body, text: message.plainText } }; }
}
