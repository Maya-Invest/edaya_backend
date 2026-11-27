import type { OtpEmailPort, OtpMessage } from "@edaya/account";
import type { BusinessEmailPort, BusinessMessage, EmailSendInput, EmailTransportPort, InvitationEmailPort, InvitationMessage, SubmissionResult } from "@edaya/core";

import { EmailSubmissionRejected } from "./transport";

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
    const en = message.locale === "en";
    const code = message.code.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
    const subject = en ? "Your EDAYA verification code" : "Votre code de vérification EDAYA";
    const body = en ? `Your code is valid for ${message.validityMinutes} minutes.` : `Votre code est valable ${message.validityMinutes} minutes.`;
    return this.submit(message.destination, subject, `<p>${code}</p><p>${body}</p>`, message.attemptId, `${message.code}\n${body}`);
  }
}
export class CloudflareInvitationEmail extends EmailDelivery implements InvitationEmailPort {
  sendInvitationEmail(message: InvitationMessage): Promise<SubmissionResult> {
    const escapeHtml = (value: string): string => value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll("\"", "&quot;");
    const safeUrl = escapeHtml(message.inviteUrl);
    const school = escapeHtml(message.schoolName);
    const ctaLabel = message.locale === "fr" ? "Accepter l’invitation" : "Accept invitation";
    const expiry = message.locale === "fr"
      ? `Valable jusqu’au ${escapeHtml(message.expiresAt)}.`
      : `Valid until ${escapeHtml(message.expiresAt)}.`;
    const instructionText = message.locale === "fr"
      ? `Ouvrez ce lien pour accepter votre invitation : ${message.inviteUrl}. Valable jusqu’au ${message.expiresAt}.`
      : `Open this link to accept your invitation: ${message.inviteUrl}. Valid until ${message.expiresAt}.`;
    const copy = message.body.replaceAll("{{inviteUrl}}", safeUrl);
    const html = `${copy}<p>${school} — <a href="${safeUrl}">${ctaLabel}</a> (${expiry})</p><p>${safeUrl}</p>`;
    return this.submit(
      message.destination,
      message.subject.replaceAll("{{inviteUrl}}", message.inviteUrl),
      html,
      message.attemptId,
      `${message.schoolName} — ${instructionText}`,
    );
  }
}
export class CloudflareBusinessEmail extends EmailDelivery implements BusinessEmailPort {
  sendBusinessEmail(message: BusinessMessage): Promise<SubmissionResult> { return this.submit(message.destination, message.subject, message.body, message.attemptId, message.plainText, message.correlation); }
}
